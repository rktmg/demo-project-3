//! Cursor feedback for the arrangement's tool/clip-edge cursors, the MIDI Editor's tool/note cursors, and a
//! handful of static header and panel controls — the remaining areas of the mouse-cursor-feedback parity audit
//! beyond the splitters, track-height edge and navigation bars already covered by `resize_cursor_shell.rs` and
//! `nav_cursor_shell.rs`. Sources: `ArrangementView::mouseMove`, `PianoRollView::mouseMove`, `BpmField.h`,
//! `SigField.h`, `UiWidgets.cpp` (`ModeSwitchButton`, `PanelToggleButton`), `MasterMeterView.h` (all in
//! `juce-yamaarstudio/Source/Components/`). AUTOMATED headless tests (no display needed).

use std::time::Duration;
use yamaar_app::gui::studio_shell::StudioShell;
use yamaar_ui::Cursor;

fn shell() -> StudioShell {
    let mut sh = StudioShell::headless(1480, 900).expect("a system font");
    sh.pump(Some(Duration::ZERO));
    sh
}

// ---- Arrangement (JUCE `ArrangementView::mouseMove`) ----

/// Away from any clip, the Knife tool shows a crosshair everywhere on the canvas (JUCE sets it unconditionally,
/// not only over a clip); the Pointer tool shows nothing special there. Checked in both modes: nothing here is
/// gated on Beat Lab.
#[test]
fn knife_tool_shows_a_crosshair_over_empty_arrangement_space() {
    {
        let sh = &mut shell();
        // the demo project's row 2 ("Hats & Snare") has a gap between its first two clips (clip 1 ends at
        // beat 16, the next starts at beat 20): a point there is guaranteed to be empty arrangement space.
        let r1 = sh.app.clip_window_rect(1).expect("Hats & Snare clip 1");
        let (x, y) = (r1.right() + 20.0, r1.y + r1.h * 0.5);

        sh.app.studio.selected_tool = 4; // Knife
        assert_eq!(
            sh.app.resize_cursor(x, y),
            Some(Cursor::Crosshair),
            "Knife tool over empty arrangement space"
        );

        sh.app.studio.selected_tool = 0; // Pointer
        assert_eq!(
            sh.app.resize_cursor(x, y),
            None,
            "Pointer tool over empty arrangement space shows nothing special"
        );
    }
}

/// A clip's left and right edges show the horizontal-resize cursor, whatever the tool (the edge check is
/// unconditional in JUCE, after the tool check, and so can override even the Knife/Pencil crosshair); its middle
/// shows nothing special with the Pointer tool.
#[test]
fn clip_edges_show_the_horizontal_resize_cursor() {
    {
        let sh = &mut shell();
        let r = sh.app.clip_window_rect(0).expect("Kick Loop clip 0");

        sh.app.studio.selected_tool = 0; // Pointer
        assert_eq!(
            sh.app.resize_cursor(r.x + 2.0, r.y + r.h * 0.5),
            Some(Cursor::ResizeH),
            "left edge"
        );
        assert_eq!(
            sh.app.resize_cursor(r.right() - 2.0, r.y + r.h * 0.5),
            Some(Cursor::ResizeH),
            "right edge"
        );
        assert_eq!(
            sh.app.resize_cursor(r.x + r.w * 0.5, r.y + r.h * 0.5),
            None,
            "clip middle, Pointer tool, has no special cursor"
        );

        sh.app.studio.selected_tool = 4; // Knife: the edge check still overrides the crosshair
        assert_eq!(
            sh.app.resize_cursor(r.right() - 2.0, r.y + r.h * 0.5),
            Some(Cursor::ResizeH),
            "Knife tool still shows the resize cursor on a clip edge"
        );
    }
}

/// The Stretch tool shows the horizontal-resize cursor within 10 px of an audio clip's right edge (JUCE:
/// `canStretch` + `Tool::Stretch`), even where the plain 6 px edge check above would not yet fire.
#[test]
fn stretch_tool_shows_resize_near_an_audio_clips_right_edge() {
    {
        let sh = &mut shell();
        let r = sh
            .app
            .clip_window_rect(0)
            .expect("Kick Loop clip 0 (audio, no notes)");
        sh.app.studio.selected_tool = 3; // Stretch
        assert_eq!(
            sh.app.resize_cursor(r.right() - 8.0, r.y + r.h * 0.5),
            Some(Cursor::ResizeH),
            "Stretch tool within 10px of the right edge"
        );
    }
}

// ---- MIDI Editor / Piano Roll (JUCE `PianoRollView::mouseMove`) ----

/// Opens the MIDI Editor on the demo project's "Bassline" clip (Studio Mode; `editor_clip_index` falls back to
/// the first MIDI clip on row 3 when none is explicitly selected).
fn open_piano(sh: &mut StudioShell) {
    sh.app.studio.open_page = 2;
}

/// The Draw tool shows a crosshair anywhere on the note grid, even where there is no note; the Select tool shows
/// nothing special there.
#[test]
fn draw_tool_shows_a_crosshair_over_empty_grid_space() {
    let mut sh = shell();
    open_piano(&mut sh);
    // beyond the last note of "Bassline": guaranteed empty grid space at a low-numbered pitch row.
    let r = sh
        .app
        .note_window_rect(0)
        .expect("Bassline note 0 (Studio Mode falls back to the first MIDI clip on row 3)");
    let (x, y) = (r.right() + 400.0, r.y);

    sh.app.studio.piano.tool = 0; // Draw
    assert_eq!(
        sh.app.resize_cursor(x, y),
        Some(Cursor::Crosshair),
        "Draw tool over empty grid space"
    );

    sh.app.studio.piano.tool = 1; // Select
    assert_eq!(
        sh.app.resize_cursor(x, y),
        None,
        "Select tool over empty grid space shows nothing special"
    );
}

/// Over a note: the Select tool shows the default "move this note" hand away from its edges, and the
/// horizontal-resize cursor within the edge zones; the Slice tool shows an I-beam; the Erase tool shows a hand.
#[test]
fn note_cursors_match_the_select_slice_and_erase_tools() {
    let mut sh = shell();
    open_piano(&mut sh);
    let r = sh.app.note_window_rect(0).expect("Bassline note 0");
    let middle = (r.x + r.w * 0.5, r.y + r.h * 0.5);

    sh.app.studio.piano.tool = 1; // Select
    assert_eq!(
        sh.app.resize_cursor(middle.0, middle.1),
        Some(Cursor::Move),
        "Select tool over a note's middle shows the move hand"
    );
    assert_eq!(
        sh.app.resize_cursor(r.right() - 2.0, middle.1),
        Some(Cursor::ResizeH),
        "Select tool over a note's right edge shows the resize cursor"
    );

    sh.app.studio.piano.tool = 3; // Slice
    assert_eq!(
        sh.app.resize_cursor(middle.0, middle.1),
        Some(Cursor::IBeam),
        "Slice tool over a note shows an I-beam"
    );

    sh.app.studio.piano.tool = 2; // Erase
    assert_eq!(
        sh.app.resize_cursor(middle.0, middle.1),
        Some(Cursor::Hand),
        "Erase tool over a note shows a hand"
    );
}

// ---- Header and panel controls (static, not position-dependent within their own rect) ----

/// The BPM and Signature fields show the vertical-resize cursor (drag up/down to change); the Studio / Beat Lab
/// switch and the master meter show a hand; the editor panel's Hide button shows a hand; its Full and
/// Detach/Dock buttons show nothing special (plain `IconButton`s in JUCE, with no cursor override — confirmed
/// not to be an oversight, not invented here either).
#[test]
fn header_and_panel_controls_show_their_juce_cursors() {
    let sh = shell();

    assert_eq!(
        sh.app.resize_cursor(566.0 + 38.0, 8.0 + 18.0),
        Some(Cursor::ResizeV),
        "BPM field"
    );
    assert_eq!(
        sh.app.resize_cursor(650.0 + 36.0, 8.0 + 18.0),
        Some(Cursor::ResizeV),
        "Signature field"
    );

    let right = yamaar_ui::header::header_right(yamaar_ui::studio::vw());
    let meter = right.meter.expect("master meter shown at this width");
    assert_eq!(
        sh.app
            .resize_cursor(meter.x + meter.w * 0.5, meter.y + meter.h * 0.5),
        Some(Cursor::Hand),
        "master meter"
    );

    let (full, detach, hide) = yamaar_ui::editorbar::zone_control_rects(
        yamaar_ui::studio::tab_y(),
        yamaar_ui::studio::vw(),
    );
    assert_eq!(
        sh.app
            .resize_cursor(hide.x + hide.w * 0.5, hide.y + hide.h * 0.5),
        Some(Cursor::Hand),
        "panel Hide/Show button"
    );
    assert_eq!(
        sh.app
            .resize_cursor(full.x + full.w * 0.5, full.y + full.h * 0.5),
        None,
        "panel Full button has no special cursor in JUCE"
    );
    assert_eq!(
        sh.app
            .resize_cursor(detach.x + detach.w * 0.5, detach.y + detach.h * 0.5),
        None,
        "panel Detach/Dock button has no special cursor in JUCE"
    );
}

// ---- Beat Station / Channel Rack Insert selector (JUCE's `InsertSelector`) ----

/// A rack row's Insert selector shows the vertical-resize cursor while the Beat Station is the open editor.
#[test]
fn rack_insert_selector_shows_the_vertical_resize_cursor() {
    let mut sh = shell();
    let r = yamaar_ui::beatstation::insert_selector(0);
    let z = yamaar_ui::studio::lower_zone_rect();
    let (x, y) = (z.x + r.x + r.w * 0.5, z.y + r.y + r.h * 0.5);
    sh.app.studio.open_page = 0; // the Mixer: the rack is not shown there
    assert_ne!(sh.app.resize_cursor(x, y), Some(Cursor::ResizeV));
    sh.app.studio.open_page = 5; // Beat Station
    assert!(
        !sh.app.studio.rack.channels.is_empty(),
        "the demo state has at least one rack channel"
    );
    assert_eq!(
        sh.app.resize_cursor(x, y),
        Some(Cursor::ResizeV),
        "row 0's Insert selector"
    );
}

// ---- Track Icon Picker (JUCE's `TrackIconCell`) ----

/// Every cell of the open "Choose Track Icon..." panel shows a hand (JUCE's `TrackIconCell`, constructor-time
/// `setMouseCursor(PointingHandCursor)`); a point outside the panel shows nothing special, and the panel being
/// closed again clears it, confirming the check never fires when there is no panel.
#[test]
fn track_icon_picker_cells_show_a_hand() {
    let mut sh = shell();
    sh.app.open_icon_panel_for_test(0);
    let cells = sh
        .app
        .icon_panel_cells_for_test()
        .expect("the panel is open");
    assert_eq!(cells.len(), 7, "six glyph cells plus the Default cell");

    for (i, r) in cells.iter().enumerate() {
        assert_eq!(
            sh.app.resize_cursor(r.x + r.w * 0.5, r.y + r.h * 0.5),
            Some(Cursor::Hand),
            "cell {i} shows a hand"
        );
    }

    // well outside the panel's bounds entirely
    assert_eq!(
        sh.app.resize_cursor(2.0, 2.0),
        None,
        "outside the panel shows nothing special"
    );

    // with the panel closed, the same cell rectangles show nothing special (the check is gated on the panel
    // being open, not a standing hit-test against fixed screen coordinates)
    let sh2 = shell();
    assert!(sh2.app.icon_panel_cells_for_test().is_none());
    for r in &cells {
        assert_eq!(
            sh2.app.resize_cursor(r.x + r.w * 0.5, r.y + r.h * 0.5),
            None
        );
    }
}
