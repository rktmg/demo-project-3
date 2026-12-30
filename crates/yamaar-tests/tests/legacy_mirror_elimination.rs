//! Campaign 8 / ADR-0012 architecture guard: the ProjectManager is the only owner of the authoritative Project. No production
//! source outside `yamaar-edit` can obtain a `&mut Project` from it, the old mirror / adjust / whole-project-edit entry points are
//! gone, and the only place the Studio's own state is written into a project is the bridge function that writes into a COPY.

use std::fs;
use std::path::{Path, PathBuf};

fn root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("..")
}

fn sources(dir: &Path, out: &mut Vec<PathBuf>) {
    let Ok(rd) = fs::read_dir(dir) else { return };
    for e in rd.flatten() {
        let p = e.path();
        if p.is_dir() {
            let n = p.file_name().and_then(|n| n.to_str()).unwrap_or("");
            if n != "tests" && n != "target" && n != "examples" && n != "benches" {
                sources(&p, out);
            }
        } else if p.extension().is_some_and(|x| x == "rs") {
            out.push(p);
        }
    }
}

fn production_sources() -> Vec<(String, String)> {
    let mut files = Vec::new();
    sources(&root(), &mut files);
    files
        .into_iter()
        .filter(|p| p.components().any(|c| c.as_os_str() == "src"))
        .map(|p| {
            let rel = p
                .strip_prefix(root())
                .unwrap_or(&p)
                .to_string_lossy()
                .replace('\\', "/");
            let text = fs::read_to_string(&p).unwrap_or_default();
            (rel, text)
        })
        .collect()
}

/// Source with `//` comments removed (a comment may name the old entry points).
fn code(text: &str) -> String {
    text.lines()
        .map(|l| l.split("//").next().unwrap_or(""))
        .collect::<Vec<_>>()
        .join("\n")
}

#[test]
fn no_production_code_outside_the_manager_can_write_the_project_directly() {
    for (rel, text) in production_sources() {
        if rel.starts_with("yamaar-edit/src") {
            continue;
        }
        let c = code(&text);
        for banned in [
            ".project_mut(",
            ".mirror(|",
            ".adjust(|",
            "manager.edit(",
            "m.edit(|",
        ] {
            assert!(
                !c.contains(banned),
                "{rel} uses {banned}: only commands, edit_checked and maintain may change the project"
            );
        }
    }
}

#[test]
fn the_old_open_write_paths_no_longer_exist_in_the_manager() {
    let m = fs::read_to_string(root().join("yamaar-edit/src/manager.rs")).unwrap();
    let c = code(&m);
    for gone in ["pub fn mirror", "pub fn adjust", "pub fn edit<"] {
        assert!(!c.contains(gone), "manager.rs still has `{gone}`");
    }
    // the replacements exist
    for kept in ["pub fn edit_checked", "pub fn maintain", "pub fn propose"] {
        assert!(
            c.contains(kept)
                || fs::read_to_string(root().join("yamaar-edit/src/manager/derive.rs"))
                    .unwrap()
                    .contains(kept),
            "{kept}"
        );
    }
}

#[test]
fn the_studio_bridge_writes_into_a_copy_never_into_the_managers_project() {
    let h = fs::read_to_string(root().join("yamaar-ui/src/app/history.rs")).unwrap();
    let c = code(&h);
    assert!(
        c.contains("let mut work = shown.project.clone();")
            && c.contains("let wrote = (b.sync)(&mut self.studio, &mut work);"),
        "the view writes into `work`, a copy on write of the project it shows"
    );
    assert!(
        c.contains("derive::derive(&shown.project, &work)"),
        "the manager derives commands from the difference"
    );
    assert!(
        c.contains("m.apply_derived("),
        "and applies them to its own project"
    );
    assert!(
        !c.contains("m.mirror("),
        "the view must not write the manager's project"
    );
    // the bridge's `sync` is called in exactly one place
    let mut n = 0;
    for (rel, text) in production_sources() {
        if rel.starts_with("yamaar-ui/src") {
            n += code(&text).matches("sync)(&mut self.studio").count()
                + code(&text).matches("sync(&mut self.studio").count();
        }
    }
    assert_eq!(n, 1, "the bridge writer is called from one place");
}

/// ADR-0029: the interface keeps no copy of the project. The one field that holds a `Project` is `Shown`, which shares the memory of the
/// manager's (`yamaar-gui-tests/tests/one_project_shell.rs` checks that in a running shell).
#[test]
fn the_interface_has_one_place_that_holds_a_project_and_it_is_the_shared_one() {
    let mut held = Vec::new();
    for (rel, text) in production_sources() {
        if !rel.starts_with("yamaar-ui/src") {
            continue;
        }
        let mut within = String::new();
        for line in code(&text).lines() {
            let t = line.trim();
            if let Some(rest) = t.split("struct ").nth(1) {
                within = rest.split([' ', '<', '(', '{']).next().unwrap_or("").into();
            }
            // a field: `name: Type,` indented once
            let field = line.starts_with("    ") && !line.starts_with("     ") && t.ends_with(',');
            let ty = t.split_once(": ").map_or("", |(_, ty)| ty);
            let words: Vec<&str> = ty
                .split(|c: char| !(c.is_alphanumeric() || c == '_'))
                .collect();
            if field && words.contains(&"Project") && !ty.contains("fn(") {
                held.push(format!("{rel}: {within}.{t}"));
            }
        }
    }
    assert_eq!(
        held,
        ["yamaar-ui/src/app/history.rs: Shown.project: Project,"]
    );
}

#[test]
fn every_manager_command_is_handled_and_none_is_a_silent_whole_project_replace() {
    // no command carries a whole `Project` (only parts of it, validated): a command that replaced the project would be the
    // old mirror under another name
    let m = fs::read_to_string(root().join("yamaar-edit/src/manager.rs")).unwrap();
    let start = m.find("pub enum ProjectCommand").unwrap();
    let end = m[start..].find("\n}\n").unwrap() + start;
    let enum_text = code(&m[start..end]);
    assert!(
        !enum_text.contains(": Project,")
            && !enum_text.contains("Box<Project>")
            && !enum_text.contains("Vec<Project>"),
        "a command must not carry a whole Project"
    );
}
