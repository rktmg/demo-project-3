//! Files breadcrumb (sidebar completion, part E): the clickable path above the Files list.
//!
//! Real directories in a temporary HOME (spaces, non-ASCII names, a user-added root, a folder that is deleted afterwards).
//! Run on Linux and, as a Windows program, under Wine (drive letters); NOT VERIFIED on Windows itself or on macOS. A permission error is only checked when the process is not root (root can read everything).

use std::path::PathBuf;
use yamaar_app::browser_source::FsSource;
use yamaar_gfx::Rect;
use yamaar_ui::app::StudioApp;
use yamaar_ui::browser::{breadcrumb, crumb_boxes, BrowserLayout, BrowserSource, Crumb};

fn places() -> Vec<(String, String)> {
    vec![
        ("Home".into(), "/home/ann".into()),
        ("Desktop".into(), "/home/ann/Desktop".into()),
        ("Music".into(), "/home/ann/Music".into()),
        ("Studio Drive".into(), "/mnt/Studio Drive".into()),
    ]
}

fn labels(c: &[Crumb]) -> Vec<&str> {
    c.iter().map(|c| c.label.as_str()).collect()
}

#[test]
fn the_breadcrumb_starts_at_the_longest_known_place_and_keeps_real_paths() {
    let c = breadcrumb("/home/ann/Music/Mi Música ñ 日本/Sub Folder", &places());
    assert_eq!(
        labels(&c),
        ["Files", "Music", "Mi Música ñ 日本", "Sub Folder"]
    );
    assert_eq!(c[0].path, "", "Files = the roots view");
    assert_eq!(c[1].path, "/home/ann/Music");
    // Windows joins with its own separator
    let path = |c: &Crumb| c.path.replace(std::path::MAIN_SEPARATOR, "/");
    assert_eq!(path(&c[2]), "/home/ann/Music/Mi Música ñ 日本");
    assert_eq!(path(&c[3]), "/home/ann/Music/Mi Música ñ 日本/Sub Folder");
    // Desktop beats Home; Home is used for the rest
    assert_eq!(
        labels(&breadcrumb("/home/ann/Desktop/x", &places())),
        ["Files", "Desktop", "x"]
    );
    assert_eq!(
        labels(&breadcrumb("/home/ann/Documents/a b", &places())),
        ["Files", "Home", "Documents", "a b"]
    );
    // a user root with a space in its name
    assert_eq!(
        labels(&breadcrumb("/mnt/Studio Drive/Projects", &places())),
        ["Files", "Studio Drive", "Projects"]
    );
    // nothing known: from the file-system root; a prefix that is only textual does not count ("/home/anna" is not "/home/ann")
    let c = breadcrumb("/home/anna/Music", &places());
    assert_eq!(labels(&c), ["Files", "/", "home", "anna", "Music"]);
    assert_eq!(path(&c[1]), "/");
    assert_eq!(path(&c[2]), "/home");
    // no folder = just "Files"
    assert_eq!(labels(&breadcrumb("", &places())), ["Files"]);
    assert_eq!(
        labels(&breadcrumb("/home/ann/Music", &places())),
        ["Files", "Music"]
    );
}

/// A drive is a segment of its own that leads to its root, not to "the current folder of that drive".
#[cfg(windows)]
#[test]
fn a_drive_letter_is_the_first_segment_and_leads_to_the_root_of_the_drive() {
    let at = [("Music".to_string(), r"C:\Users\Ann\Music".to_string())];
    let c = breadcrumb(r"D:\Samples\Kick drums", &at);
    assert_eq!(labels(&c), ["Files", "D:", "Samples", "Kick drums"]);
    let paths: Vec<&str> = c.iter().map(|c| c.path.as_str()).collect();
    assert_eq!(paths, ["", r"D:\", r"D:\Samples", r"D:\Samples\Kick drums"]);
    let c = breadcrumb(r"C:\Users\Ann\Music\Loops", &at);
    assert_eq!(labels(&c), ["Files", "Music", "Loops"]);
    assert_eq!(c[2].path, r"C:\Users\Ann\Music\Loops");
}

#[test]
fn long_paths_shorten_from_the_left_and_the_last_segment_stays() {
    let strip = Rect::new(0.0, 0.0, 260.0, 22.0);
    let deep = breadcrumb(
        "/home/ann/Music/aaaaaaaaaa/bbbbbbbbbb/cccccccccc/dddddddddd/eeeeeeeeee",
        &places(),
    );
    let boxes = crumb_boxes(strip, &deep);
    assert!(boxes.last().unwrap().last && boxes.last().unwrap().text == "eeeeeeeeee");
    assert_eq!(boxes[0].text, "...", "hidden segments are one ... box");
    let first_shown = deep.iter().position(|c| c.label == boxes[1].text).unwrap();
    assert_eq!(
        boxes[0].path,
        deep[first_shown - 1].path,
        "it leads to the nearest hidden folder"
    );
    assert!(boxes
        .iter()
        .all(|b| b.rect.x >= strip.x - 0.01 && b.rect.right() <= strip.right() + 20.0));
    for w in boxes.windows(2) {
        assert!(w[0].rect.right() <= w[1].rect.x, "no overlap");
    }
    // a name longer than 18 characters is cut, not allowed to push the others away
    let long = breadcrumb(
        "/home/ann/Music/an-extremely-long-folder-name-indeed",
        &places(),
    );
    let b = crumb_boxes(Rect::new(0.0, 0.0, 300.0, 22.0), &long);
    assert!(
        b.last().unwrap().text.ends_with("...") && b.last().unwrap().text.chars().count() <= 18
    );
    // wide enough: everything is shown, nothing hidden
    let all = crumb_boxes(Rect::new(0.0, 0.0, 600.0, 22.0), &deep);
    assert_eq!(all.len(), deep.len());
}

fn side() -> Rect {
    Rect::new(0.0, 52.0, 320.0, 900.0 - 52.0 - 24.0)
}

fn click_crumb(a: &mut StudioApp, label: &str) {
    let lay = BrowserLayout::new(side(), Some(7));
    let boxes = crumb_boxes(
        lay.crumbs.expect("Files has a breadcrumb strip"),
        &a.studio.browser.crumbs(),
    );
    let b = boxes
        .iter()
        .find(|b| b.text == label)
        .unwrap_or_else(|| panic!("no crumb {label}: {boxes:?}"));
    assert!(
        a.mouse_down(b.rect.x + 4.0, b.rect.y + 4.0),
        "the click on {label} was handled"
    );
    a.mouse_up();
}

#[test]
fn clicking_a_segment_opens_that_real_directory_and_errors_are_explained() {
    let root: PathBuf = std::env::temp_dir().join(format!("yamaar-crumb-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    let home = root.join("home");
    let music = home.join("Music");
    let deep = music.join("Mi Música ñ 日本").join("Sub Folder");
    std::fs::create_dir_all(&deep).unwrap();
    std::fs::create_dir_all(home.join("Desktop")).unwrap();
    std::fs::create_dir_all(home.join("Documents")).unwrap();
    std::fs::write(deep.join("kick one.wav"), b"RIFF").unwrap();
    std::fs::write(music.join("Mi Música ñ 日本").join("lead.mid"), b"MThd").unwrap();
    let drive = root.join("Studio Drive").join("Projects");
    std::fs::create_dir_all(&drive).unwrap();
    std::fs::write(drive.join("beat.wav"), b"RIFF").unwrap();
    std::env::set_var("HOME", &home);
    std::env::set_var("YAMAAR_CONFIG_DIR", root.join("cfg"));
    let src = FsSource::new();
    src.add_folder(&root.join("Studio Drive").to_string_lossy(), true)
        .unwrap();
    let mut a = StudioApp::new();
    a.set_browser_source(Box::new(src));
    // open the Files category
    let lay = BrowserLayout::new(side(), None);
    assert!(a.mouse_down(lay.chips[7].x + 40.0, lay.chips[7].y + 10.0));
    a.mouse_up();
    assert_eq!(a.studio.browser.open, Some(7));
    assert_eq!(
        labels(&a.studio.browser.crumbs()),
        ["Files"],
        "nothing selected yet"
    );
    // go to a deep folder through the breadcrumb API, as the click handler does, and then use real clicks to go up
    a.navigate_files(&deep.to_string_lossy());
    let c = a.studio.browser.crumbs();
    assert_eq!(
        labels(&c),
        ["Files", "Music", "Mi Música ñ 日本", "Sub Folder"]
    );
    assert_eq!(
        a.studio
            .browser
            .rows
            .iter()
            .map(|r| r.name.as_str())
            .collect::<Vec<_>>(),
        ["kick one.wav"]
    );
    click_crumb(&mut a, "Mi Música ñ 日本");
    assert_eq!(
        a.studio.browser.files_dir.as_deref(),
        Some(music.join("Mi Música ñ 日本").to_string_lossy().as_ref())
    );
    let names: Vec<&str> = a
        .studio
        .browser
        .rows
        .iter()
        .map(|r| r.name.as_str())
        .collect();
    assert_eq!(
        names,
        ["Sub Folder", "lead.mid"],
        "folders first, then the MIDI file"
    );
    click_crumb(&mut a, "Music");
    assert_eq!(
        a.studio
            .browser
            .rows
            .iter()
            .map(|r| r.name.as_str())
            .collect::<Vec<_>>(),
        ["Mi Música ñ 日本"]
    );
    // the last segment is where we are: clicking it does nothing
    let before = a.studio.browser.files_dir.clone();
    click_crumb(&mut a, "Music");
    assert_eq!(a.studio.browser.files_dir, before);
    // Files goes back to the roots view with the tree navigation as before
    click_crumb(&mut a, "Files");
    assert_eq!(a.studio.browser.files_dir, None);
    let roots: Vec<&str> = a
        .studio
        .browser
        .rows
        .iter()
        .map(|r| r.name.as_str())
        .collect();
    assert_eq!(
        roots,
        ["Projects"]
            .iter()
            .map(|_| "Studio Drive")
            .collect::<Vec<_>>(),
        "{roots:?}"
    );
    // the existing tree navigation still works: a folder row opens in place, and selecting it shows its path
    let k = a
        .studio
        .browser
        .rows
        .iter()
        .position(|r| r.name == "Studio Drive")
        .unwrap();
    let lay = BrowserLayout::new(side(), Some(7));
    let l = lay.list.unwrap();
    assert!(a.mouse_down(
        l.x + 60.0,
        l.y + k as f32 * yamaar_ui::browser::ROW_H + 10.0
    ));
    a.mouse_up();
    assert!(a
        .studio
        .browser
        .open_folders
        .iter()
        .any(|f| f.ends_with("Studio Drive")));
    assert_eq!(
        labels(&a.studio.browser.crumbs()),
        ["Files", "Studio Drive"]
    );
    // a user root's own segments: "Studio Drive" > Projects
    a.navigate_files(&drive.to_string_lossy());
    assert_eq!(
        labels(&a.studio.browser.crumbs()),
        ["Files", "Studio Drive", "Projects"]
    );
    assert_eq!(a.studio.browser.rows[0].name, "beat.wav");
    // the folder is deleted behind our back: a clear message, the breadcrumb stays, and the parent can be clicked
    std::fs::remove_dir_all(&drive).unwrap();
    a.navigate_files(&drive.to_string_lossy());
    assert!(a.studio.browser.rows.is_empty());
    assert!(
        a.studio.browser.hint.contains("cannot be read"),
        "{}",
        a.studio.browser.hint
    );
    assert_eq!(
        labels(&a.studio.browser.crumbs()),
        ["Files", "Studio Drive", "Projects"]
    );
    click_crumb(&mut a, "Studio Drive");
    assert!(
        !a.studio.browser.hint.contains("cannot be read"),
        "{}",
        a.studio.browser.hint
    );
    assert_eq!(
        a.studio.browser.files_dir.as_deref(),
        Some(drive.parent().unwrap().to_string_lossy().as_ref())
    );
    // a permission error (skipped when running as root, who can read everything)
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let locked = music.join("locked");
        std::fs::create_dir_all(&locked).unwrap();
        std::fs::set_permissions(&locked, std::fs::Permissions::from_mode(0o000)).unwrap();
        if std::fs::read_dir(&locked).is_err() {
            a.navigate_files(&locked.to_string_lossy());
            assert!(a.studio.browser.hint.contains("cannot be read"));
            assert_eq!(labels(&a.studio.browser.crumbs()).last(), Some(&"locked"));
        } else {
            eprintln!(
                "permission-error case skipped: the process can read an unreadable folder (root)"
            );
        }
        std::fs::set_permissions(&locked, std::fs::Permissions::from_mode(0o755)).unwrap();
    }
    // leaving Files for another category forgets the navigation
    let lay = BrowserLayout::new(side(), Some(7));
    assert!(a.mouse_down(lay.chips[4].x + 40.0, lay.chips[4].y + 10.0));
    a.mouse_up();
    assert_eq!(a.studio.browser.files_dir, None);
    let _ = std::fs::remove_dir_all(&root);
}
