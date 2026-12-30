//! Format v22 / ADR-0008 through the real shell: Channel Rack edits are typed project commands (validated, atomic, one undo step
//! each) and the project's rack, not a copy, is what the rack shows. AUTOMATED headless tests.

use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;
use yamaar_app::gui::studio_shell::StudioShell;
use yamaar_model::rack::Rack;

fn shell() -> StudioShell {
    static N: AtomicUsize = AtomicUsize::new(0);
    let dir = std::env::temp_dir().join(format!(
        "yamaar-rackt-{}-{}",
        N.fetch_add(1, Ordering::Relaxed),
        std::process::id()
    ));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let p = yamaar_app::templates::build("Beat Making", 120.0, 4);
    let path = dir.join("song.json");
    std::fs::write(&path, yamaar_project::write_project_string(&p)).unwrap();
    let mut sh = StudioShell::headless(1480, 900).expect("a system font");
    sh.load_project(path.to_str().unwrap(), true).unwrap();
    sh.pump(Some(Duration::ZERO));
    sh.app.studio.open_page = 5;
    sh.app.clear_history();
    sh
}

fn rack(sh: &StudioShell) -> Rack {
    Rack::read(&sh.project().expect("a project").raw).expect("the template has a rack")
}

fn typed(sh: &StudioShell) -> u64 {
    sh.app.manager.as_ref().unwrap().typed_count()
}

fn click(sh: &mut StudioShell, x: f32, y: f32) {
    sh.app.mouse_down(x, y);
    sh.app.mouse_up_at(Some((x, y)));
    sh.pump(Some(Duration::ZERO));
}

#[test]
fn channel_mute_is_a_typed_command_the_project_holds_with_one_exact_undo_step() {
    let mut sh = shell();
    assert!(!rack(&sh).channels.is_empty());
    let before = sh.project().unwrap().clone();
    let t0 = typed(&sh);
    let z = yamaar_ui::studio::lower_zone_rect();
    let r = yamaar_ui::beatstation::mute_btn(0);
    click(&mut sh, z.x + r.x + r.w / 2.0, z.y + r.y + r.h / 2.0);
    assert_eq!(typed(&sh), t0 + 1, "one typed command");
    assert!(rack(&sh).channels[0].mute, "the project holds it");
    assert!(sh.app.studio.rack.channels[0].mute, "the rack shows it");
    assert!(sh.app.undo());
    sh.pump(Some(Duration::ZERO));
    assert_eq!(
        *sh.project().unwrap(),
        before,
        "undo returns the exact project"
    );
    assert!(!sh.app.studio.rack.channels[0].mute);
    assert!(!sh.app.undo(), "exactly one step");
    assert!(sh.app.redo());
    assert!(rack(&sh).channels[0].mute);
}

#[test]
fn painting_steps_and_adding_a_pattern_are_typed_and_undoable() {
    let mut sh = shell();
    // a new pattern: own step, selected
    let n = rack(&sh).patterns.len();
    let t0 = typed(&sh);
    let z = yamaar_ui::studio::lower_zone_rect();
    sh.app.mouse_down(z.x + 650.0, z.y + 15.0);
    sh.app.mouse_up();
    sh.app.mouse_down(z.x + 650.0, z.y + 15.0);
    sh.app.mouse_up();
    sh.pump(Some(Duration::ZERO));
    assert_eq!(rack(&sh).patterns.len(), n + 1);
    assert!(typed(&sh) > t0);
    let id = rack(&sh).patterns.last().unwrap().id;
    assert_eq!(
        sh.app.studio.rack.selected_pattern,
        id.get(),
        "the new pattern is selected"
    );
    // a step painted in it is a SetStep and the project holds it
    let ch = rack(&sh).channels[0].id;
    let (x, y) = {
        use yamaar_ui::beatstation as bs;
        (
            z.x + bs::CONTROLS_W + 3.0 * bs::CELL_W + bs::CELL_W / 2.0,
            z.y + bs::row_y(0) + bs::ROW_H / 2.0,
        )
    };
    click(&mut sh, x, y);
    let pat = rack(&sh).patterns.into_iter().find(|p| p.id == id).unwrap();
    assert!(
        pat.rows
            .iter()
            .any(|r| r.channel == ch && r.steps.iter().any(|s| s.index == 3 && s.on)),
        "the step is in the project: {pat:?}"
    );
    assert!(sh.app.undo(), "the step is one undo step");
    sh.pump(Some(Duration::ZERO));
    let pat = rack(&sh).patterns.into_iter().find(|p| p.id == id).unwrap();
    assert!(pat.rows.iter().all(|r| r.steps.is_empty()), "undone");
    assert!(sh.app.undo(), "the new pattern is one undo step");
    sh.pump(Some(Duration::ZERO));
    assert_eq!(rack(&sh).patterns.len(), n);
}

#[test]
fn the_model_refuses_what_the_view_could_not_make_valid() {
    // a command for a channel that is not in the rack is refused and the project is untouched
    let mut sh = shell();
    let before = sh.project().unwrap().clone();
    let r = sh
        .app
        .apply_command(yamaar_edit::manager::ProjectCommand::SetStep {
            pattern: yamaar_model::ids::PatternId::new(rack(&sh).patterns[0].id.get()),
            channel: yamaar_model::ids::ChannelId::new(9999),
            step: 1,
            state: Some((100, true)),
        });
    assert!(r.is_err());
    assert_eq!(*sh.project().unwrap(), before);
}
