//! Alt+letter and F10 open the menu bar (not on macOS, which has its own menu keys).
#![cfg(not(target_os = "macos"))]
use yamaar_app::gui::studio_shell::StudioShell;
use yamaar_window as w;

fn alt() -> w::Modifiers {
    w::Modifiers {
        alt: true,
        ..Default::default()
    }
}

#[test]
fn alt_letters_open_the_matching_menu_and_a_second_press_closes_it() {
    let mut sh = StudioShell::headless(1480, 900).expect("a system font");
    for (c, i) in [('f', 0), ('e', 1), ('v', 2), ('o', 3), ('w', 4), ('h', 5)] {
        assert!(sh.handle_key_down(&w::Key::Char(c), &alt()), "Alt+{c}");
        assert_eq!(sh.app.open_menu_index(), Some(i), "Alt+{c}");
    }
    assert!(sh.handle_key_down(&w::Key::Char('h'), &alt()));
    assert_eq!(sh.app.open_menu_index(), None);
    // a letter that is no menu does nothing here; without Alt the letter is not a menu key
    sh.handle_key_down(&w::Key::Char('q'), &alt());
    assert_eq!(sh.app.open_menu_index(), None);
}

#[test]
fn f10_opens_the_first_menu() {
    let mut sh = StudioShell::headless(1480, 900).expect("a system font");
    assert!(sh.handle_key_down(&w::Key::F(10), &w::Modifiers::default()));
    assert_eq!(sh.app.open_menu_index(), Some(0));
    assert!(!sh.app.menu_entries().is_empty());
}
