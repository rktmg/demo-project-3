//! Step 4 of the UI/UX fix campaign: Full mode must give the editor the *whole* arrangement area — toolbar, clip
//! bar, ruler and track list included (JUCE `MainComponent::resized()` hides all of `songEditor` on `dockedFull`,
//! none of those rows is a separate top-level component, and gives `lowerZone` the entire remaining rect right
//! under the header) — not just the space below the track list's own top. This must hold identically for each of
//! the six editors (Mixer, Device, MIDI Editor, Plugins, Audio Editor, Beat Station), in both Studio and Beat Lab,
//! and must restore exactly on Full-off. AUTOMATED headless tests (no display needed).

use yamaar_app::gui::studio_shell::StudioShell;
use yamaar_ui::editorbar::zone_control_rects;
use yamaar_ui::studio::{arrangement_top, full_body_h, lower_h, mixer_y, side_w, tab_y, vh, vw};

fn shell() -> StudioShell {
    StudioShell::headless(1480, 900).expect("a system font")
}

fn center(r: yamaar_gfx::Rect) -> (f32, f32) {
    (r.x + r.w / 2.0, r.y + r.h / 2.0)
}

fn click(sh: &mut StudioShell, x: f32, y: f32) {
    let (px, py) = sh.to_device(x, y);
    sh.pointer_down(px as f32, py as f32);
    sh.app.mouse_up();
    sh.render();
}

fn full_button(sh: &mut StudioShell) {
    let (full, _, _) = zone_control_rects(tab_y(), vw());
    let (x, y) = center(full);
    click(sh, x, y);
}

/// The lower zone's geometry right now: `(top of the tab strip, top of the editor body, editor body height)`.
fn geometry() -> (f32, f32, f32) {
    (tab_y(), mixer_y(), lower_h())
}

/// `open_page` values, in `LOWER_TABS` order: 0 Mixer, 1 Device, 2 MIDI Editor, 3 Plugins, 4 Audio Editor,
/// 5 Beat Station (the `_` arm of `draw_editor_body`'s match is Mixer, so 0 and anything unmapped fall there too).
const EDITORS: [(usize, &str); 6] = [
    (0, "Mixer"),
    (1, "Device"),
    (2, "MIDI Editor"),
    (3, "Plugins"),
    (4, "Audio Editor"),
    (5, "Beat Station"),
];

#[test]
fn full_gives_every_editor_the_same_maximal_zone() {
    let mut sh = shell();
    for all_inserts in [false, true] {
        if all_inserts {
            sh.app
                .menu_command(yamaar_ui::appmenu::cmd::VIEW_ALL_INSERTS);
        }
        for (page, name) in EDITORS {
            sh.app.studio.open_page = page;
            sh.app.studio.panel.full = false;
            sh.app.studio.panel.hidden = false;
            sh.render();
            let docked = geometry();
            assert!(
                !sh.app.studio.panel.full,
                "{name} (all_inserts={all_inserts}): starts docked"
            );

            full_button(&mut sh);
            assert!(
                sh.app.studio.panel.full,
                "{name} (all_inserts={all_inserts}): Full engaged"
            );
            let (strip_top, body_top, body_h) = geometry();
            assert_eq!(
                strip_top,
                arrangement_top(),
                "{name} (all_inserts={all_inserts}): the tab strip reaches the top of the whole arrangement \
                 (right under the header), not just the track list's own top"
            );
            assert_eq!(
                body_h,
                full_body_h(),
                "{name} (all_inserts={all_inserts}): the editor body is the Full height"
            );
            assert!(
                body_top > strip_top,
                "{name} (all_inserts={all_inserts}): the body sits below its own tab strip"
            );

            full_button(&mut sh);
            assert!(
                !sh.app.studio.panel.full,
                "{name} (all_inserts={all_inserts}): Full disengaged"
            );
            assert_eq!(
                geometry(),
                docked,
                "{name} (all_inserts={all_inserts}): restores exactly to its pre-Full geometry"
            );
        }
    }
}

#[test]
fn full_is_pixel_identical_between_studio_and_beat_lab_for_every_editor() {
    // Step 3 already pins Mixer's own scroll bar as identical between modes; this is the Step 4 analogue for the
    // lower zone itself: whichever editor is open, Full's geometry must not depend on which mode drew it.
    let mut sh = shell();
    let mut studio_geoms = Vec::new();
    for (page, _) in EDITORS {
        sh.app.studio.open_page = page;
        sh.app.studio.panel.full = true;
        sh.render();
        studio_geoms.push(geometry());
    }
    sh.app
        .menu_command(yamaar_ui::appmenu::cmd::VIEW_ALL_INSERTS);
    for (i, (page, name)) in EDITORS.iter().enumerate() {
        sh.app.studio.open_page = *page;
        sh.app.studio.panel.full = true;
        sh.render();
        assert_eq!(
            geometry(),
            studio_geoms[i],
            "{name}: Full's geometry must be identical in Beat Lab and Studio"
        );
    }
}

#[test]
fn full_leaves_no_dead_band_for_any_editor_and_the_header_and_sidebar_stay_live() {
    // the generic sweep in `editor_panel_states.rs` already proves this for the default (Mixer) editor; repeating it
    // per editor here guards against a future per-editor click/zone special case reintroducing a dead band.
    let mut sh = shell();
    for all_inserts in [false, true] {
        if all_inserts {
            sh.app
                .menu_command(yamaar_ui::appmenu::cmd::VIEW_ALL_INSERTS);
        }
        for (page, name) in EDITORS {
            sh.app.studio.open_page = page;
            sh.app.studio.panel.full = false;
            sh.app.studio.panel.hidden = false;
            sh.render();
            full_button(&mut sh);
            let ax = side_w() + 200.0;
            for y in [55.0, 70.0, 100.0, 130.0, 300.0] {
                assert!(
                    !sh.app.arrangement_hidden_at(ax, y),
                    "{name} (all_inserts={all_inserts}): y={y} in the old toolbar/clip-bar/ruler/track-list band \
                     must be live editor space, not a dead zone"
                );
            }
            assert!(
                !sh.app.arrangement_hidden_at(side_w() - 10.0, 70.0),
                "{name} (all_inserts={all_inserts}): the side browser still takes its own input"
            );
            assert!(
                !sh.app.arrangement_hidden_at(ax, 40.0),
                "{name} (all_inserts={all_inserts}): the header still takes its own input"
            );
            assert!(
                tab_y() + full_body_h() <= vh(),
                "{name} (all_inserts={all_inserts}): the Full zone never overruns the window"
            );
        }
    }
}
