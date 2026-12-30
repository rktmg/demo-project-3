//! Tooltips of the Sends editor rows (checkpoint 08cq): level, on / off, pre-fader, mute and remove. AUTOMATED headless tests.

use std::time::Duration;
use yamaar_app::gui::studio_shell::StudioShell;
use yamaar_gfx::Rect;
use yamaar_model::{Project, Track, TrackKind};

fn shell(name: &str) -> StudioShell {
    let dir = std::env::temp_dir().join(format!("yamaar-sends-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let mut sh = StudioShell::headless(1480, 900).expect("a system font");
    let mut p = Project::new("sends", "Sends");
    p.tracks = vec![
        Track::new(1, "Vox", TrackKind::Audio),
        Track::new(3, "Return A", TrackKind::Return),
        Track::new(4, "Return B", TrackKind::Return),
        Track::new(2, "Master", TrackKind::Master),
    ];
    let path = dir.join("song.json");
    std::fs::write(&path, yamaar_project::write_project_string(&p)).unwrap();
    sh.load_project(path.to_str().unwrap(), true).unwrap();
    sh.pump(Some(Duration::ZERO));
    sh.app.clear_history();
    sh
}

fn centre(r: Rect) -> (f32, f32) {
    (r.x + r.w / 2.0, r.y + r.h / 2.0)
}

fn click(sh: &mut StudioShell, at: (f32, f32)) {
    sh.app.mouse_down(at.0, at.1);
    sh.app.mouse_up_at(Some(at));
}

/// The Sends row of strip `i`.
fn sends_row(i: usize) -> (f32, f32) {
    (
        325.0 + i as f32 * yamaar_ui::mixer::STRIP_W + 40.0,
        yamaar_ui::studio::mixer_y() + yamaar_ui::mixer::EFFECTS_BOTTOM + 8.0,
    )
}

fn open_and_add(sh: &mut StudioShell, ret: &str) {
    click(sh, sends_row(0));
    let (l, _) = sh.app.sends_panel_view().expect("the editor is open");
    click(sh, centre(l.add.unwrap()));
    let e = sh
        .app
        .menu_entries()
        .into_iter()
        .find(|e| e.0 == format!("Send to {ret}"))
        .expect("menu entry");
    let at = centre(e.2);
    assert!(sh.app.mouse_down(at.0, at.1));
}

#[test]
fn send_row_tips() {
    let mut sh = shell("tips");
    open_and_add(&mut sh, "Return A");
    let (l, _) = sh.app.sends_panel_view().expect("open");
    let g = l.rows[0];
    let cases = [
        (
            g.level,
            "Send level (double-click for 0 dB, right-click for automation)",
        ),
        (g.on, "Send on / off (off = bypassed)"),
        (
            g.pre,
            "Pre-fader: the send ignores the track's fader and pan (on) / post-fader (off)",
        ),
        (g.mute, "Mute this send"),
        (g.remove, "Remove this send"),
    ];
    for (r, text) in cases {
        let (x, y) = centre(r);
        sh.app.mouse_move(x, y);
        sh.app.tick(0.7);
        assert_eq!(sh.app.tooltip_now().expect("a tip").2, text);
    }
}
