//! Button hover feedback through the real shell and the "painter" layer's own draw functions: a JUCE-reference
//! control must light up the instant the pointer enters it (no click needed), clear again when the pointer leaves it
//! or leaves the window, never light up while disabled, move cleanly between adjacent controls, and coexist with the
//! tooltip system rather than depend on it. This is the regression test for the bug where tooltips worked but the
//! matching hover visual did not: the "painter" functions (header, toolbar, editor bar, mixer, track list) had no
//! way to learn the pointer's position at paint time (see `StudioState::hover_pos`, `StudioApp::mouse_move`).
//! AUTOMATED headless tests.

use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;
use yamaar_app::gui::studio_shell::StudioShell;

fn shell() -> StudioShell {
    static N: AtomicUsize = AtomicUsize::new(0);
    let dir = std::env::temp_dir().join(format!(
        "yamaar-hovercov-{}-{}",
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
    sh.app.clear_history(); // nothing to undo: Undo starts disabled
    sh
}

fn px(sh: &mut StudioShell, at: (f32, f32)) -> u32 {
    sh.render();
    sh.canvas.pixmap().get(at.0 as u32, at.1 as u32)
}

// A few pixels in from a button's top-left corner, clear of its centred glyph: the hover wash covers the whole
// plate, but the glyph paints over the plate's centre afterwards and would hide the wash there.
const PLAY: (f32, f32) = (404.0 + 4.0, 9.0 + 4.0);
const STOP: (f32, f32) = (480.0 + 4.0, 9.0 + 4.0);
const UNDO: (f32, f32) = (288.0 + 3.0, 10.0 + 3.0);

#[test]
fn header_button_lights_up_on_hover_and_clears_on_leave() {
    let mut sh = shell();
    let baseline = px(&mut sh, PLAY);
    sh.app.mouse_move(PLAY.0, PLAY.1);
    let hovered = px(&mut sh, PLAY);
    assert_ne!(
        baseline, hovered,
        "the Play button must show a hover highlight the instant the pointer is over it, with no click"
    );
    sh.app.tip_leave();
    let left = px(&mut sh, PLAY);
    assert_eq!(
        baseline, left,
        "the pointer leaving the window must clear the hover highlight, same as it clears the tooltip"
    );
}

#[test]
fn moving_between_adjacent_header_buttons_moves_the_highlight() {
    let mut sh = shell();
    let play_base = px(&mut sh, PLAY);
    let stop_base = px(&mut sh, STOP);
    sh.app.mouse_move(PLAY.0, PLAY.1);
    assert_ne!(px(&mut sh, PLAY), play_base, "Play must light up");
    assert_eq!(
        px(&mut sh, STOP),
        stop_base,
        "Stop must not light up while the pointer sits on Play"
    );
    sh.app.mouse_move(STOP.0, STOP.1);
    assert_eq!(
        px(&mut sh, PLAY),
        play_base,
        "Play must return to normal the moment the pointer leaves it"
    );
    assert_ne!(
        px(&mut sh, STOP),
        stop_base,
        "Stop must light up now that the pointer is over it"
    );
}

#[test]
fn a_disabled_button_never_shows_hover_feedback() {
    let mut sh = shell();
    assert!(
        !sh.app.studio.header.can_undo,
        "a freshly cleared history has nothing to undo"
    );
    let baseline = px(&mut sh, UNDO);
    sh.app.mouse_move(UNDO.0, UNDO.1);
    let hovered = px(&mut sh, UNDO);
    assert_eq!(
        baseline, hovered,
        "a disabled Undo button must look exactly the same whether or not the pointer rests on it"
    );
}

#[test]
fn the_tooltip_and_the_hover_highlight_are_independent() {
    let mut sh = shell();
    sh.app.set_show_tooltips(true);
    let baseline = px(&mut sh, PLAY);
    sh.app.mouse_move(PLAY.0, PLAY.1);
    let hovered = px(&mut sh, PLAY);
    assert_ne!(baseline, hovered, "the hover highlight shows immediately");
    assert!(
        sh.app.tooltip_now().is_none(),
        "the tooltip itself still waits for its own delay"
    );
    sh.app.tick(0.7);
    assert!(
        sh.app.tooltip_now().is_some(),
        "the tooltip appears after its delay, independently of the hover highlight"
    );
    assert_eq!(
        px(&mut sh, PLAY),
        hovered,
        "the button must still look hovered once the tooltip has also appeared"
    );
}

#[test]
fn a_studio_toolbar_tool_button_hovers_without_affecting_the_selected_one() {
    let mut sh = shell();
    // Pointer (index 0 of `toolbar::TOOL_BUTTONS`) is selected by default; Lasso (index 1) is not. Sampled a few
    // pixels in from the button's top-left corner, clear of its centred glyph.
    let pointer = (yamaar_ui::toolbar::button_x(557.0) + 3.0, 56.0 + 7.0);
    let lasso = (yamaar_ui::toolbar::button_x(589.0) + 3.0, 56.0 + 7.0);
    let pointer_base = px(&mut sh, pointer);
    let lasso_base = px(&mut sh, lasso);
    sh.app.mouse_move(lasso.0, lasso.1);
    assert_ne!(
        px(&mut sh, lasso),
        lasso_base,
        "an unselected tool button must still show hover feedback"
    );
    assert_eq!(
        px(&mut sh, pointer),
        pointer_base,
        "the selected tool's own look must not change just because another tool is hovered"
    );
}

/// Direct, no-shell coverage of the "painter" functions themselves, for the categories a header/toolbar click path
/// does not reach: the Mixer strip's per-track Mute button and the Studio track-list header's Solo button. Each
/// compares a render with `hover_pos` over the button against one with no hover at all, so this also serves as the
/// regression test proving the fix (reverting it makes these fail).
mod painter_level {
    use yamaar_gfx::{Canvas, Rect};
    use yamaar_ui::lcd::UiFonts;
    use yamaar_ui::mixer::{draw_strip, StripState};
    use yamaar_ui::palette::preset_palette;
    use yamaar_ui::tracklist::{draw_track_header_ex, TrackHeaderState};

    fn drums() -> TrackHeaderState {
        TrackHeaderState {
            name: "Drums".into(),
            colour: yamaar_gfx::Color::argb(0xffff8a2b),
            parent_colour: None,
            selected: false,
            armed: false,
            mute: false,
            solo: false,
            show_arm: false,
            show_solo: true,
            volume: 1.0,
            pan: 0.0,
            show_knobs: true,
            icon: Some(yamaar_ui::glyphs::Glyph::Folder),
        }
    }

    #[test]
    fn mixer_strip_mute_button_hovers() {
        let p = preset_palette(0);
        let Some(f) = UiFonts::load() else {
            return;
        };
        let s = StripState {
            show_arm: true,
            ..StripState::default()
        };
        let (sx, sy, w, h) = (10.0_f32, 10.0_f32, 86.0_f32, 300.0_f32);
        // Mute's strip-local rect (`draw_strip`'s "arm / mute / solo" row: R, M, S of equal width, 22 px tall, the
        // row itself 22 px below the pan control). The exact spot sampled inside it does not matter, only that the
        // hover point used to render the "hovered" canvas lands inside this rect and that the two renders differ
        // *somewhere* inside it (comparing a whole small rect avoids any guess about where the "M" glyph itself is).
        let mute_local = Rect::new(31.0, 166.0, 23.0, 22.0);
        let hover_window = (sx + mute_local.x + 3.0, sy + mute_local.y + 3.0);
        let mut c = Canvas::new(w as u32, h as u32, 1.0);
        c.begin_frame(None);
        draw_strip(&mut c, &p, &f, sx, sy, 86.0, h - 40.0, &s, None);
        let mut c2 = Canvas::new(w as u32, h as u32, 1.0);
        c2.begin_frame(None);
        draw_strip(
            &mut c2,
            &p,
            &f,
            sx,
            sy,
            86.0,
            h - 40.0,
            &s,
            Some(hover_window),
        );
        let mut any_diff = false;
        for y in mute_local.y as u32..(mute_local.y + mute_local.h) as u32 {
            for x in mute_local.x as u32..(mute_local.x + mute_local.w) as u32 {
                let (wx, wy) = (sx as u32 + x, sy as u32 + y);
                if c.pixmap().get(wx, wy) != c2.pixmap().get(wx, wy) {
                    any_diff = true;
                }
            }
        }
        assert!(
            any_diff,
            "the Mixer strip's Mute button must change appearance under the pointer"
        );
    }

    #[test]
    fn track_header_solo_button_hovers() {
        let p = preset_palette(0);
        let Some(f) = UiFonts::load() else {
            return;
        };
        let st = drums();
        // Solo is the only arm/mute/solo button shown here (`show_arm: false`), second on row 2: x in [5+24, 5+46].
        let solo_window = (5.0 + 4.0 + 24.0 + 11.0, 3.0 + 22.0 + 4.0 + 10.0);
        let mut c = Canvas::new(400, 300, 1.0);
        c.begin_frame(None);
        draw_track_header_ex(&mut c, &p, &f, 0.0, 0.0, 72.0, 72.0, None, &st, None);
        let baseline = c.pixmap().get(solo_window.0 as u32, solo_window.1 as u32);
        let mut c2 = Canvas::new(400, 300, 1.0);
        c2.begin_frame(None);
        draw_track_header_ex(
            &mut c2,
            &p,
            &f,
            0.0,
            0.0,
            72.0,
            72.0,
            None,
            &st,
            Some(solo_window),
        );
        let hovered = c2.pixmap().get(solo_window.0 as u32, solo_window.1 as u32);
        assert_ne!(
            baseline, hovered,
            "the track header's Solo button must change appearance under the pointer"
        );
    }
}
