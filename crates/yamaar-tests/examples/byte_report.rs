//! Prints which fixtures do not re-save byte-identically and the first differing line.
use yamaar_project::{read_project_str, write_project_string};
fn main() {
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/projects");
    let mut names: Vec<_> = std::fs::read_dir(&dir)
        .unwrap()
        .map(|e| e.unwrap().file_name().into_string().unwrap())
        .filter(|n| n.ends_with(".yamaarproject"))
        .collect();
    names.sort();
    for n in names {
        let text = std::fs::read_to_string(dir.join(&n)).unwrap();
        let Ok(p) = read_project_str(&text) else {
            println!("{n}: rejected (not a project)");
            continue;
        };
        let out = write_project_string(&p);
        if out != text {
            let (a, b): (Vec<_>, Vec<_>) = (text.lines().collect(), out.lines().collect());
            let i = a
                .iter()
                .zip(&b)
                .position(|(x, y)| x != y)
                .unwrap_or(a.len().min(b.len()));
            println!(
                "{n}: differs at line {}: original {:?} / rust {:?}",
                i + 1,
                a.get(i),
                b.get(i)
            );
        }
    }
}
