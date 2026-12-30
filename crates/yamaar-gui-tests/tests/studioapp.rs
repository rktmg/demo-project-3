use yamaar_ui::app::{Screen, StudioApp};

#[test]
fn tabs_and_dashboard_hit_testing() {
    let mut a = StudioApp::new();
    assert!(a.mouse_down(640.0, 571.0));
    assert_eq!(a.studio.open_page, 3);
    assert!(a.mouse_down(370.0, 571.0));
    assert_eq!(a.studio.open_page, 0);
    assert!(a.mouse_down(22.0, 52.0 + 6.0 + 7.0 * 38.0 + 17.0));
    assert_eq!(a.screen, Screen::Dashboard);
    let back = yamaar_ui::dashboard::back_button();
    assert!(a.mouse_down(back.x + 40.0, back.y + 12.0));
    assert_eq!(a.screen, Screen::Studio);
}

#[test]
fn clicks_on_nothing_do_not_repaint() {
    let mut a = StudioApp::new();
    assert!(!a.mouse_down(5.0, 5.0));
}

#[test]
fn wheel_scrolls_track_rows_within_limits() {
    let mut a = StudioApp::new();
    let before = a.studio.max_scroll_y();
    // grow the content so that it overflows
    let extra = a.studio.tracks[0].header.clone();
    let kind = a.studio.tracks[0].kind;
    let h = a.studio.tracks[0].height;
    for _ in 0..8 {
        let at = a.studio.tracks.len() - 1;
        a.studio.tracks.insert(
            at,
            yamaar_ui::studio::StudioTrack {
                id: 0,
                origin: 0,
                studio_hidden: false,
                header: extra.clone(),
                kind,
                parent: None,
                height: h,
                lane: Default::default(),
            },
        );
    }
    assert!(a.studio.max_scroll_y() > before);
    assert!(a.wheel(600.0, 300.0, 0.0, 1.0));
    assert!(a.studio.nav.scroll_y > 0.0);
    for _ in 0..100 {
        a.wheel(600.0, 300.0, 0.0, 1.0);
    }
    assert_eq!(a.studio.nav.scroll_y, a.studio.max_scroll_y());
    assert!(a.wheel(600.0, 300.0, 0.0, -1000.0));
    assert_eq!(a.studio.nav.scroll_y, 0.0);
    assert!(!a.wheel(100.0, 300.0, 0.0, 1.0)); // outside the list/arrangement area (sidebar)
}

#[test]
fn horizontal_zoom_scroll_and_thumb_drag() {
    let mut a = StudioApp::new();
    let g = yamaar_ui::studio::nav_geometry();
    let ppb0 = a.studio.view.ppb;
    // zoom in via the + button, then out
    let c = (g.h_zoom_in.x + 4.0, g.h_zoom_in.y + 4.0);
    assert!(a.mouse_down(c.0, c.1));
    assert!(a.studio.view.ppb > ppb0);
    let c = (g.h_zoom_out.x + 4.0, g.h_zoom_out.y + 4.0);
    assert!(a.mouse_down(c.0, c.1));
    assert!((a.studio.view.ppb - ppb0).abs() < 1e-9);
    // drag the thumb to the far right: scroll hits the maximum
    let tx = g.hbar.x + 1.0 + a.studio.h_thumb_len() * 0.5;
    let ty = g.hbar.y + 5.0;
    assert!(a.mouse_down(tx, ty));
    assert!(a.mouse_drag(tx + 5000.0, ty));
    assert_eq!(a.studio.view.scroll_x, a.studio.max_scroll_x());
    a.mouse_up();
    assert!(!a.mouse_drag(0.0, 0.0), "no drag after release");
    // horizontal wheel notch scrolls back
    assert!(a.wheel(600.0, 300.0, -1.0, 0.0));
    assert!(a.studio.view.scroll_x < a.studio.max_scroll_x());
}

#[test]
fn transport_buttons_and_playback() {
    let mut a = StudioApp::new();
    assert!(a.mouse_down(420.0, 26.0)); // Play
    assert!(a.studio.header.playing);
    assert!(a.tick(1.0));
    assert!(
        a.studio.view.playhead_beats > 1.5,
        "124 bpm advances ~2 beats per second"
    );
    assert_ne!(a.studio.header.position, "1.1.000");
    assert!(a.mouse_down(458.0, 26.0)); // Pause keeps the position
    let at = a.studio.view.playhead_beats;
    assert!(!a.studio.header.playing && !a.tick(1.0));
    assert_eq!(a.studio.view.playhead_beats, at);
    assert!(a.mouse_down(496.0, 26.0)); // Stop rewinds
    assert_eq!(a.studio.view.playhead_beats, 0.0);
    assert_eq!(a.studio.header.position, "1.1.000");
    assert!(a.mouse_down(534.0, 26.0)); // Record starts playing
    assert!(a.studio.header.recording && a.studio.header.playing);
    assert!(a.mouse_down(969.0, 26.0)); // Loop
    assert!(a.studio.header.loop_on);
}

#[test]
fn bpm_editing_and_space_key() {
    use yamaar_ui::app::AppKey::*;
    let mut a = StudioApp::new();
    assert!(a.mouse_down(600.0, 26.0));
    for c in "90".chars() {
        assert!(a.key(Char(c)));
    }
    assert_eq!(a.studio.header.bpm, "90");
    assert!(a.key(Enter));
    assert_eq!(a.studio.header.bpm, "90.00");
    // invalid value restores the previous one
    a.mouse_down(600.0, 26.0);
    a.key(Char('5'));
    a.key(Enter);
    assert_eq!(a.studio.header.bpm, "90.00");
    // escape and clicking elsewhere cancel
    a.mouse_down(600.0, 26.0);
    a.key(Char('1'));
    a.key(Escape);
    assert_eq!(a.studio.header.bpm, "90.00");
    a.mouse_down(600.0, 26.0);
    a.key(Char('1'));
    a.mouse_down(640.0, 571.0);
    assert_eq!(a.studio.header.bpm, "90.00");
    // space toggles playback when not editing
    assert!(a.key(Space));
    assert!(a.studio.header.playing);
}

#[test]
fn mixer_buttons_fader_and_pan() {
    use yamaar_ui::mixer::{strip_geometry, STRIP_W};
    let mut a = StudioApp::new();
    let (strips, _) = yamaar_ui::studio::mixer_strips(&a.studio);
    let (ax, ay) = (325.0f32, 586.0f32);
    let h = 900.0 - 24.0 - 586.0;
    let i = 3; // Bass
    let g = strip_geometry(STRIP_W, h, &strips[i]);
    let sx = ax + i as f32 * STRIP_W;
    // mute button
    assert!(a.mouse_down(sx + g.mute.x + 3.0, ay + g.mute.y + 3.0));
    assert!(a.studio.tracks[i].header.mute);
    // fader: click near the top = max, drag to the bottom = 0
    let fx = sx + g.fader.x + g.fader.w * 0.5;
    assert!(a.mouse_down(fx, ay + g.fader.y));
    a.mouse_up();
    assert!(a.studio.tracks[i].header.volume > 1.2);
    assert!(a.mouse_down(fx, ay + g.fader.y + 20.0));
    assert!(a.mouse_drag(fx, ay + g.fader.y + g.fader.h + 50.0));
    assert_eq!(a.studio.tracks[i].header.volume, 0.0);
    a.mouse_up();
    // pan: drag right
    let p0 = a.studio.tracks[i].header.pan;
    assert!(a.mouse_down(sx + g.pan.x + 10.0, ay + g.pan.y + 10.0));
    assert!(a.mouse_drag(sx + g.pan.x + 60.0, ay + g.pan.y + 10.0));
    assert!(a.studio.tracks[i].header.pan > p0 + 0.4);
    a.mouse_up();
    // clicking empty strip area selects the track
    assert!(a.mouse_down(sx + 40.0, ay + 8.0));
    assert!(a.studio.tracks[i].header.selected);
}

#[test]
fn undo_redo_and_one_entry_per_gesture() {
    use yamaar_ui::mixer::{strip_geometry, STRIP_W};
    let mut a = StudioApp::new();
    let (strips, _) = yamaar_ui::studio::mixer_strips(&a.studio);
    let h = 900.0 - 24.0 - 586.0;
    let i = 1;
    let g = strip_geometry(STRIP_W, h, &strips[i]);
    let sx = 325.0 + i as f32 * STRIP_W;
    let v0 = a.studio.tracks[i].header.volume;
    // one fader gesture = press + many drag steps = a single undo entry
    let fx = sx + g.fader.x + g.fader.w * 0.5;
    a.mouse_down(fx, 586.0 + g.fader.y + 30.0);
    for k in 0..10 {
        a.mouse_drag(fx, 586.0 + g.fader.y + 30.0 + k as f32 * 5.0);
    }
    a.mouse_up();
    assert!(a.studio.header.can_undo);
    assert_ne!(a.studio.tracks[i].header.volume, v0);
    assert!(a.studio.header.unsaved, "unsaved");
    assert!(a.key(yamaar_ui::app::AppKey::Undo));
    assert_eq!(a.studio.tracks[i].header.volume, v0);
    assert!(!a.studio.header.can_undo && a.studio.header.can_redo);
    assert!(!a.key(yamaar_ui::app::AppKey::Undo), "nothing left to undo");
    assert!(a.key(yamaar_ui::app::AppKey::Redo));
    assert_ne!(a.studio.tracks[i].header.volume, v0);
    // header buttons do the same
    assert!(a.mouse_down(303.0, 26.0)); // Undo
    assert_eq!(a.studio.tracks[i].header.volume, v0);
    // Save asks the host
    assert!(a.mouse_down(269.0, 26.0));
    assert!(a.save_requested);
    a.mark_saved();
    assert!(!a.studio.header.unsaved, "saved");
}

fn clip_centre(a: &StudioApp, i: usize) -> (f32, f32) {
    let g = yamaar_ui::studio::nav_geometry();
    let rows = yamaar_ui::studio::arrangement_rows(&a.studio);
    let cl = &a.studio.clips[i];
    let r = yamaar_ui::arrangement::clip_rect(&a.studio.view, &rows[cl.row], cl);
    (g.hbar.x + r.x + r.w * 0.5, 144.0 + r.y + r.h * 0.5)
}

#[test]
fn clip_select_move_delete_and_undo() {
    let mut a = StudioApp::new();
    let n = a.studio.clips.len();
    let i = 0;
    let (cx, cy) = clip_centre(&a, i);
    assert!(a.mouse_down(cx, cy));
    assert!(a.studio.clips[i].selected);
    assert_eq!(a.studio.clips.iter().filter(|c| c.selected).count(), 1);
    // drag right by 4 beats = 4 * ppb px
    let s0 = a.studio.clips[i].start;
    let ppb = a.studio.view.ppb as f32;
    a.mouse_drag(cx + 4.0 * ppb + 2.0, cy);
    a.mouse_up();
    assert!(
        (a.studio.clips[i].start - (s0 + 4.0)).abs() < 1e-9,
        "snapped to the quarter beat"
    );
    assert!(a.key(yamaar_ui::app::AppKey::Undo));
    assert!((a.studio.clips[i].start - s0).abs() < 1e-9);
    // delete the selected clip, undo restores it
    let (cx, cy) = clip_centre(&a, i);
    a.mouse_down(cx, cy);
    a.mouse_up();
    assert!(a.key(yamaar_ui::app::AppKey::Delete));
    assert_eq!(a.studio.clips.len(), n - 1);
    assert!(a.key(yamaar_ui::app::AppKey::Undo));
    assert_eq!(a.studio.clips.len(), n);
    // clicking empty arrangement space (same row, far right of every clip) deselects
    let (cx, cy) = clip_centre(&a, i);
    a.mouse_down(cx, cy);
    a.mouse_up();
    assert!(a.studio.clips[i].selected);
    let g = yamaar_ui::studio::nav_geometry();
    let rows = yamaar_ui::studio::arrangement_rows(&a.studio);
    let _r = yamaar_ui::arrangement::clip_rect(
        &a.studio.view,
        &rows[a.studio.clips[i].row],
        &a.studio.clips[i],
    );
    // shorten the clip so there is empty space to its right, on the same row
    a.studio.clips[i].length = 2.0;
    let rows = yamaar_ui::studio::arrangement_rows(&a.studio);
    let r = yamaar_ui::arrangement::clip_rect(
        &a.studio.view,
        &rows[a.studio.clips[i].row],
        &a.studio.clips[i],
    );
    let gap = r.x + r.w + 5.0;
    assert!(
        !a.studio.clips.iter().any(|c| c.row == a.studio.clips[i].row
            && c.start as f32 * a.studio.view.ppb as f32 <= gap
            && (c.start + c.length) as f32 * a.studio.view.ppb as f32 >= gap),
        "spot is free"
    );
    assert!(a.mouse_down(g.hbar.x + gap, cy));
    assert!(a.studio.clips.iter().all(|c| !c.selected));
    assert!(
        !a.key(yamaar_ui::app::AppKey::Delete),
        "nothing selected, nothing deleted"
    );
}

#[test]
fn clip_resize_split_and_duplicate() {
    let mut a = StudioApp::new();
    let i = 0;
    a.studio.clips[i].length = 4.0;
    let ppb = a.studio.view.ppb as f32;
    // resize: grab the right edge (inside the 6 px zone), drag 2 beats right
    let g = yamaar_ui::studio::nav_geometry();
    let rows = yamaar_ui::studio::arrangement_rows(&a.studio);
    let r = yamaar_ui::arrangement::clip_rect(
        &a.studio.view,
        &rows[a.studio.clips[i].row],
        &a.studio.clips[i],
    );
    let (ex, ey) = (g.hbar.x + r.right() - 2.0, 144.0 + r.y + r.h * 0.5);
    assert!(a.mouse_down(ex, ey));
    a.mouse_drag(ex + 2.0 * ppb, ey);
    a.mouse_up();
    assert!((a.studio.clips[i].length - 6.0).abs() < 1e-9);
    assert!(a.key(yamaar_ui::app::AppKey::Undo));
    assert!((a.studio.clips[i].length - 4.0).abs() < 1e-9);
    // split at the playhead (clip is selected by the press above)
    a.studio.clips[i].start = 0.0;
    a.studio.clips[i].selected = true;
    a.studio.view.playhead_beats = 1.5;
    let n = a.studio.clips.len();
    assert!(a.key(yamaar_ui::app::AppKey::Split));
    assert_eq!(a.studio.clips.len(), n + 1);
    let right = a.studio.clips.last().unwrap().clone();
    assert_eq!(
        (right.start, right.length, right.trim_beats),
        (1.5, 2.5, 1.5)
    );
    assert_eq!(a.studio.clips[i].length, 1.5);
    assert!(a.key(yamaar_ui::app::AppKey::Undo));
    assert_eq!(a.studio.clips.len(), n);
    // duplicate: the copy starts at the end and becomes the selection
    assert!(a.key(yamaar_ui::app::AppKey::Duplicate));
    let copy = a.studio.clips.last().unwrap();
    assert!(copy.selected && copy.start == 4.0 && copy.id != 0);
    assert!(!a.studio.clips[i].selected);
}

fn abs_clip_rect(a: &StudioApp, i: usize) -> (f32, f32, f32, f32) {
    let g = yamaar_ui::studio::nav_geometry();
    let rows = yamaar_ui::studio::arrangement_rows(&a.studio);
    let cl = &a.studio.clips[i];
    let r = yamaar_ui::arrangement::clip_rect(&a.studio.view, &rows[cl.row], cl);
    (g.hbar.x + r.x, 144.0 + r.y, r.w, r.h)
}

fn pick_tool(a: &mut StudioApp, i: usize) {
    let tx = yamaar_ui::toolbar::TOOL_BUTTONS[i].1;
    assert!(a.mouse_down(tx + 15.0, 70.0));
    assert_eq!(a.studio.selected_tool, i);
}

#[test]
fn snap_dropdown_follows_the_original_choices() {
    let mut a = StudioApp::new();
    assert_eq!(
        a.studio.snap_beats(),
        1.0,
        "default snap is 1/4 of a bar-beat = 1 beat, index 3 = \"1/4\""
    );
    let (snap, ins) =
        yamaar_ui::clipbar::combo_rects(yamaar_gfx::Rect::new(325.0, 88.0, 1155.0, 32.0));
    assert_eq!((snap.x, snap.w), (887.0, 80.0));
    assert_eq!(ins.x, 1055.0);
    // open, hover, choose "1/16" (index 5)
    assert!(a.mouse_down(snap.x + 5.0, snap.y + 5.0));
    let item = |i: usize| {
        (
            snap.x + 10.0,
            snap.bottom() + 1.0 + 4.0 + i as f32 * 24.0 + 12.0,
        )
    };
    let (x, y) = item(5);
    assert!(a.mouse_move(x, y));
    assert!(a.mouse_down(x, y));
    assert_eq!(a.studio.snap_index, 5);
    assert_eq!(a.studio.snap_beats(), 0.25);
    assert_eq!(a.studio.clip_bar.snap, "1/16");
    assert_eq!(a.studio.snap(1.13), 1.25);
    // the footer shows it too, and an outside click only closes a popup
    assert!(a.mouse_down(snap.x + 5.0, snap.y + 5.0));
    assert!(a.mouse_down(100.0, 700.0));
    assert_eq!(a.studio.snap_index, 5);
    // Off: no snapping at all
    a.mouse_down(snap.x + 5.0, snap.y + 5.0);
    let (x, y) = item(0);
    a.mouse_down(x, y);
    assert_eq!(a.studio.snap(1.13), 1.13);
}

#[test]
fn knife_lasso_range_marquee_and_shift() {
    let mut a = StudioApp::new();
    let i = 0;
    a.studio.clips[i].length = 8.0;
    // Knife: split at the snapped click position
    pick_tool(&mut a, 4);
    let n = a.studio.clips.len();
    let (x, y, _w, h) = abs_clip_rect(&a, i);
    let ppb = a.studio.view.ppb as f32;
    assert!(a.mouse_down(x + 3.0 * ppb + 4.0, y + h * 0.5));
    assert_eq!(a.studio.clips.len(), n + 1);
    assert_eq!(a.studio.clips[i].length, 3.0);
    assert_eq!(a.studio.clips.last().unwrap().start, 3.0);
    a.mouse_up();
    assert_eq!(a.studio.clip_bar.selected_clips, 1);
    // Marquee (Pointer tool) over empty space selects what it touches; Shift keeps the old selection
    pick_tool(&mut a, 0);
    for c in &mut a.studio.clips {
        c.selected = false;
    }
    let (x, y, w2, h) = abs_clip_rect(&a, i);
    let g = yamaar_ui::studio::nav_geometry();
    // beats 9..15 of this row are empty in the demo: rubber band from there back over the clip's left part
    let gap = g.hbar.x + 12.0 * a.studio.view.ppb as f32;
    assert!(a.mouse_down(gap, y + h * 0.5));
    assert!(a.mouse_drag(x + 5.0, y + h * 0.5));
    assert!(a.overlay.marquee.is_some());
    a.mouse_up();
    assert!(
        a.studio.clips[i].selected,
        "marquee touching the clip selects it"
    );
    assert_eq!(
        a.studio.clip_bar.selected_clips,
        a.studio.clips.iter().filter(|c| c.selected).count()
    );
    // Shift + marquee on empty space far from any clip keeps the existing selection
    a.shift = true;
    a.mouse_down(gap, y + h * 0.5);
    a.mouse_up();
    a.shift = false;
    assert!(a.studio.clips[i].selected);
    // Lasso: a loop around a clip's centre selects it
    pick_tool(&mut a, 1);
    for c in &mut a.studio.clips {
        c.selected = false;
    }
    let (cx, cy) = (x + w2 * 0.5, y + h * 0.5);
    // start on empty space far right, then drag a loop around the clip centre
    let sx = gap;
    assert!(a.mouse_down(sx, cy - 20.0));
    for p in [
        (cx + 30.0, cy - 6.0),
        (cx - 30.0, cy - 6.0),
        (cx - 30.0, cy + 6.0),
        (cx + 30.0, cy + 6.0),
        (cx + 30.0, cy - 6.0),
    ] {
        a.mouse_drag(p.0, p.1);
    }
    a.mouse_up();
    assert!(
        a.studio.clips[i].selected,
        "lasso around the clip centre selects it"
    );
    // Range: dragging in a row shows a range and reports it in the status line
    pick_tool(&mut a, 2);
    assert!(a.mouse_down(sx - 2.0 * ppb, cy));
    a.mouse_drag(sx + 2.0 * ppb, cy);
    a.mouse_up();
    assert!(
        a.studio.status_message.starts_with("Range: "),
        "{}",
        a.studio.status_message
    );
    assert!(a.studio.status_message.ends_with("(UI mock selection)"));
}

#[test]
fn resize_left_trims_midi_notes_and_audio_offset() {
    let mut a = StudioApp::new();
    // a MIDI clip with notes
    let i = a
        .studio
        .clips
        .iter()
        .position(|c| !c.notes.is_empty())
        .expect("demo has a MIDI clip");
    let c0 = a.studio.clips[i].clone();
    a.studio.clips[i].start = 8.0;
    a.studio.clips[i].length = 8.0;
    let (x, y, _, h) = abs_clip_rect(&a, i);
    let ppb = a.studio.view.ppb as f32;
    assert!(a.mouse_down(x + 2.0, y + h * 0.5));
    a.mouse_drag(x + 2.0 + 2.0 * ppb, y + h * 0.5);
    a.mouse_up();
    let c = &a.studio.clips[i];
    assert_eq!(c.start, 10.0);
    assert_eq!(c.length, 6.0);
    // every remaining note moved 2 beats earlier relative to the clip start; notes wholly before the cut are gone
    assert!(c.notes.len() <= c0.notes.len());
    for n in &c.notes {
        assert!(n.start >= 0.0);
    }
}

fn choose(a: &mut StudioApp, text: &str) {
    let e = a
        .menu_entries()
        .into_iter()
        .find(|(t, _, _)| t == text)
        .unwrap_or_else(|| panic!("menu has no {text:?}"));
    assert!(e.1, "{text} should be enabled");
    assert!(a.mouse_down(e.2.x + 10.0, e.2.y + e.2.h * 0.5));
    assert!(a.menu_entries().is_empty());
}

#[test]
fn clip_context_menu_rename_reverse_split_delete() {
    let mut a = StudioApp::new();
    let i = a
        .studio
        .clips
        .iter()
        .position(|c| !c.notes.is_empty())
        .expect("MIDI clip");
    let (x, y, _, h) = abs_clip_rect(&a, i);
    assert!(a.context_click(x + 20.0, y + h * 0.5));
    let names: Vec<_> = a.menu_entries().into_iter().map(|e| e.0).collect();
    assert_eq!(
        names,
        [
            "Open in MIDI editor",
            "Split at playhead",
            "Duplicate",
            "Copy",
            "Cut",
            "Reverse",
            "Rename...",
            "Locate audio file...",
            "Delete"
        ]
    );
    assert!(a.studio.clips[i].selected);
    let locate = a
        .menu_entries()
        .into_iter()
        .find(|e| e.0.starts_with("Locate"))
        .unwrap();
    assert!(!locate.1, "source is present");

    // Reverse: note starts mirror inside the clip, and it is one undo step
    let before = a.studio.clips[i].notes.clone();
    choose(&mut a, "Reverse");
    let after = a.studio.clips[i].notes.clone();
    let len = a.studio.clips[i].length;
    assert_eq!(before.len(), after.len());
    let mut want: Vec<f64> = before
        .iter()
        .map(|n| (len - (n.start + n.length)).max(0.0))
        .collect();
    want.sort_by(|a, b| a.partial_cmp(b).unwrap());
    let got: Vec<f64> = after.iter().map(|n| n.start).collect();
    assert_eq!(got, want);
    assert!(a.undo());
    assert_eq!(
        a.studio.clips[i]
            .notes
            .iter()
            .map(|n| n.start)
            .collect::<Vec<_>>(),
        before.iter().map(|n| n.start).collect::<Vec<_>>()
    );

    // Rename through the modal prompt (typing, Backspace, Enter), undoable
    let old = a.studio.clips[i].name.clone();
    assert!(a.context_click(x + 20.0, y + h * 0.5));
    choose(&mut a, "Rename...");
    assert_eq!(a.prompt_text(), Some(old.as_str()));
    for _ in 0..old.chars().count() {
        assert!(a.key(yamaar_ui::app::AppKey::Backspace));
    }
    for ch in "Hook 2".chars() {
        assert!(a.text_input(ch));
    }
    assert!(a.key(yamaar_ui::app::AppKey::Enter));
    assert_eq!(a.prompt_text(), None);
    assert_eq!(a.studio.clips[i].name, "Hook 2");
    assert!(a.undo());
    assert_eq!(a.studio.clips[i].name, old);
    assert!(a.redo());
    assert_eq!(a.studio.clips[i].name, "Hook 2");

    // Escape cancels; an empty name keeps the old one
    assert!(a.context_click(x + 20.0, y + h * 0.5));
    choose(&mut a, "Rename...");
    a.text_input('x');
    assert!(a.key(yamaar_ui::app::AppKey::Escape));
    assert_eq!(a.studio.clips[i].name, "Hook 2");
    assert!(a.context_click(x + 20.0, y + h * 0.5));
    choose(&mut a, "Rename...");
    for _ in 0..20 {
        a.key(yamaar_ui::app::AppKey::Backspace);
    }
    assert!(a.key(yamaar_ui::app::AppKey::Enter));
    assert_eq!(a.studio.clips[i].name, "Hook 2");

    // Delete removes the selection; clicking outside only closes the menu
    let n = a.studio.clips.len();
    assert!(a.context_click(x + 20.0, y + h * 0.5));
    assert!(a.mouse_down(5.0, 5.0));
    assert!(a.menu_entries().is_empty());
    assert_eq!(a.studio.clips.len(), n);
    assert!(a.context_click(x + 20.0, y + h * 0.5));
    choose(&mut a, "Delete");
    assert_eq!(a.studio.clips.len(), n - 1);
}

#[test]
fn empty_space_context_menu_adds_clips_and_selects_all() {
    let mut a = StudioApp::new();
    let g = yamaar_ui::studio::nav_geometry();
    let rows = yamaar_ui::studio::arrangement_rows(&a.studio);
    let ppb = a.studio.view.ppb as f32;
    let (pick, x, want_beat) = (0..=36)
        .flat_map(|beat| (0..rows.len()).map(move |r| (r, beat as f64)))
        .filter(|&(r, _)| {
            matches!(
                rows[r].kind,
                yamaar_ui::arrangement::RowKind::Audio | yamaar_ui::arrangement::RowKind::Midi
            )
        })
        .filter(|&(r, _)| 144.0 + rows[r].y + rows[r].height <= g.hbar.y - 56.0) // fully visible (Master strip is pinned below)
        .map(|(r, beat)| {
            (
                r,
                g.hbar.x + beat as f32 * ppb - a.studio.view.scroll_x as f32 + 1.0,
                beat,
            )
        })
        .find(|&(r, x, _)| {
            let y = 144.0 + rows[r].y + rows[r].height * 0.5;
            !(0..a.studio.clips.len()).any(|k| {
                let (cx, cy, cw, ch) = abs_clip_rect(&a, k);
                x >= cx - 2.0 && x < cx + cw + 2.0 && y >= cy && y < cy + ch
            })
        })
        .expect("a free spot on an audio or MIDI row");
    let y = 144.0 + rows[pick].y + rows[pick].height * 0.5;
    let midi = rows[pick].kind == yamaar_ui::arrangement::RowKind::Midi;
    assert!(a.context_click(x, y));
    let entries = a.menu_entries();
    let en = |t: &str| entries.iter().find(|e| e.0 == t).unwrap().1;
    assert_eq!(en("Add MIDI clip here"), midi);
    assert_eq!(en("Add audio clip here"), !midi);
    assert!(en("Select all clips"));
    assert!(
        en("Place pattern \"Pattern 1\" here"),
        "the demo has a selected pattern"
    );

    let n = a.studio.clips.len();
    choose(
        &mut a,
        if midi {
            "Add MIDI clip here"
        } else {
            "Add audio clip here"
        },
    );
    assert_eq!(a.studio.clips.len(), n + 1);
    let c = a.studio.clips.last().unwrap();
    assert!(c.selected && c.row == pick && c.id != 0 && c.origin == 0);
    assert_eq!(c.length, 4.0, "default insert length is 1 bar");
    assert!(
        (c.start - want_beat).abs() <= 1.0,
        "snapped to the click position, got {}",
        c.start
    );
    assert!(a.undo());
    assert_eq!(a.studio.clips.len(), n);

    assert!(a.context_click(x, y));
    choose(&mut a, "Select all clips");
    assert!(a.studio.clips.iter().all(|c| c.selected));

    // Esc closes a menu; Master row and the toolbar area give no menu
    assert!(a.context_click(x, y));
    assert!(a.key(yamaar_ui::app::AppKey::Escape));
    assert!(a.menu_entries().is_empty());
    assert!(!a.context_click(600.0, 70.0));
}

fn field_centre(i: usize) -> (f32, f32) {
    let r = yamaar_ui::clipbar::field_rects(yamaar_ui::studio::clip_bar_rect())[i];
    (r.x + r.w * 0.5, r.y + r.h * 0.5)
}

fn type_text(a: &mut StudioApp, s: &str) {
    for ch in s.chars() {
        assert!(a.text_input(ch));
    }
}

#[test]
fn clip_bar_fields_edit_start_end_and_length() {
    use yamaar_ui::app::AppKey;
    let mut a = StudioApp::new();
    let i = a
        .studio
        .clips
        .iter()
        .position(|c| !c.notes.is_empty())
        .expect("MIDI clip");
    let (x, y, _, h) = abs_clip_rect(&a, i);
    assert!(a.mouse_down(x + 20.0, y + h * 0.5));
    assert_eq!(a.studio.clip_bar.selected_clips, 1);
    let (start0, len0) = (a.studio.clips[i].start, a.studio.clips[i].length);

    // Start: the first typed character replaces the selected text; Enter applies "bar.beat.tick" (4/4: bar 3 = beat 8)
    let (fx, fy) = field_centre(0);
    assert!(a.mouse_down(fx, fy));
    assert_eq!(a.studio.clip_bar.editing.as_ref().map(|e| e.field), Some(0));
    type_text(&mut a, "3.1.000");
    assert_eq!(a.studio.clip_bar.editing.as_ref().unwrap().text, "3.1.000");
    assert!(a.key(AppKey::Enter));
    assert!(a.studio.clip_bar.editing.is_none());
    assert_eq!(a.studio.clips[i].start, 8.0);
    assert_eq!(a.studio.clips[i].length, len0);
    assert_eq!(a.studio.clip_bar.start, "3.1.000");

    // End: "4" = bar 4 beat 1 = beat 12 -> length 4
    let (fx, fy) = field_centre(1);
    assert!(a.mouse_down(fx, fy));
    type_text(&mut a, "4");
    a.key(AppKey::Enter);
    assert_eq!(a.studio.clips[i].start + a.studio.clips[i].length, 12.0);

    // Length is zero-based: "0.2.480" = 2.5 beats; 0 is clamped to 1/8 beat
    let (fx, fy) = field_centre(2);
    assert!(a.mouse_down(fx, fy));
    type_text(&mut a, "0.2.480");
    a.key(AppKey::Enter);
    assert_eq!(a.studio.clips[i].length, 2.5);
    assert!(a.mouse_down(fx, fy));
    type_text(&mut a, "0");
    a.key(AppKey::Enter);
    assert_eq!(a.studio.clips[i].length, 0.125);

    // Escape cancels, Backspace edits, clicking elsewhere commits a changed text, an unchanged text is not an edit
    let undo_before = a.studio.header.can_undo;
    assert!(undo_before);
    assert!(a.mouse_down(fx, fy));
    type_text(&mut a, "9");
    assert!(a.key(AppKey::Escape));
    assert_eq!(a.studio.clips[i].length, 0.125);
    let (sx, sy) = field_centre(0);
    assert!(a.mouse_down(sx, sy));
    type_text(&mut a, "5.1.000x");
    a.key(AppKey::Backspace);
    assert_eq!(a.studio.clip_bar.editing.as_ref().unwrap().text, "5.1.000");
    assert!(a.mouse_down(700.0, 600.0)); // elsewhere
    assert!(a.studio.clip_bar.editing.is_none());
    assert_eq!(a.studio.clips[i].start, 16.0);

    // shortcuts are inactive while editing: 's' must not split
    let n = a.studio.clips.len();
    assert!(a.mouse_down(sx, sy));
    a.key(AppKey::Split);
    assert_eq!(a.studio.clips.len(), n);
    a.key(AppKey::Escape);

    // every committed change is one undo step
    for _ in 0..5 {
        assert!(a.undo());
    }
    assert!(!a.undo(), "exactly five edits were recorded");
    assert_eq!(a.studio.clips[i].start, start0);
    assert_eq!(a.studio.clips[i].length, len0);
}

#[test]
fn clip_bar_fields_follow_the_selection_rules() {
    let mut a = StudioApp::new();
    // nothing selected: all three boxes are inert
    for k in 0..3 {
        let (fx, fy) = field_centre(k);
        a.mouse_down(fx, fy);
        assert!(a.studio.clip_bar.editing.is_none());
    }
    // two clips: Start moves both by the same delta, End / Length stay disabled
    for c in a.studio.clips.iter_mut() {
        c.selected = false;
    }
    a.studio.clips[0].selected = true;
    a.studio.clips[1].selected = true;
    a.studio.refresh_clip_bar();
    let (s0, s1) = (a.studio.clips[0].start, a.studio.clips[1].start);
    let min = s0.min(s1);
    let (fx, fy) = field_centre(1);
    a.mouse_down(fx, fy);
    assert!(a.studio.clip_bar.editing.is_none());
    let (fx, fy) = field_centre(0);
    // a bar-3 start (beat 8) for the earlier clip
    let target_beats = 8.0;
    a.mouse_down(fx, fy);
    for ch in "3.1.0".chars() {
        a.text_input(ch);
    }
    a.key(yamaar_ui::app::AppKey::Enter);
    let delta = target_beats - min;
    assert!((a.studio.clips[0].start - (s0 + delta).max(0.0)).abs() < 1e-9);
    assert!((a.studio.clips[1].start - (s1 + delta).max(0.0)).abs() < 1e-9);
}

#[test]
fn time_text_parser_matches_the_original() {
    use yamaar_ui::studio::parse_time;
    assert_eq!(parse_time("1.1.000", 4, false, 99.0), 0.0);
    assert_eq!(parse_time("2", 4, false, 99.0), 4.0);
    assert_eq!(parse_time("2:3", 4, false, 99.0), 6.0);
    assert_eq!(parse_time("0.1.480", 4, true, 99.0), 1.5);
    assert_eq!(parse_time("   ", 4, false, 99.0), 99.0);
    assert_eq!(
        parse_time("abc", 4, true, 99.0),
        0.0,
        "getIntValue of garbage is 0"
    );
    assert_eq!(parse_time("1,1", 3, true, 99.0), 4.0);
}

fn header_xy(a: &StudioApp, row: usize) -> (f32, f32) {
    let mut y = 144.0 - a.studio.nav.scroll_y;
    for t in &a.studio.tracks[..row] {
        y += t.height;
    }
    (420.0, y + 20.0)
}

fn names(a: &StudioApp) -> Vec<String> {
    a.studio
        .tracks
        .iter()
        .map(|t| t.header.name.clone())
        .collect()
}

fn clip_row_of(a: &StudioApp, name: &str) -> usize {
    a.studio
        .clips
        .iter()
        .find(|c| c.name == name)
        .unwrap_or_else(|| panic!("no clip {name}"))
        .row
}

#[test]
fn track_header_menu_lists_the_original_entries() {
    let mut a = StudioApp::new();
    let (x, y) = header_xy(&a, 3);
    assert!(a.context_click(x, y));
    let e = a.menu_entries();
    let text: Vec<_> = e.iter().map(|e| e.0.as_str()).collect();
    assert_eq!(
        text,
        [
            "Rename",
            "Duplicate track",
            "Move up",
            "Move down",
            "Show automation lane",
            "Minimize track",
            "Automation",
            "Sends", // CP08by
            "Colour",
            "Choose Track Icon...",
            "MIDI channel (1)", // a MIDI track: CP08bv
            "MIDI input",       // CP08bz
            "MIDI input channel",
            "MIDI output",
            "Play the MIDI input without arming (monitor)",
            // Timeline / Master Bus checkpoint: Freeze and Bounce in place (`TrackHeader::showMenu` of the original)
            "Freeze track",
            "Bounce in place (new track)",
            "Bounce in place (replace clips)",
            "Cancel render",
            "Delete track"
        ]
    );
    assert!(a.studio.tracks[3].header.selected && a.studio.selected_track_name == "Bass");
    let on = |t: &str| e.iter().find(|e| e.0 == t).unwrap().1;
    assert!(on("Rename") && on("Duplicate track") && on("Move up") && on("Delete track"));
    assert!(
        on("Show automation lane")
            && on("Minimize track")
            && on("Choose Track Icon...")
            && on("Automation")
    );

    // the Master row (pinned below the list) cannot be duplicated, moved or deleted
    assert!(a.mouse_down(5.0, 5.0));
    let master_y = 144.0
        + (yamaar_ui::studio::nav_geometry().hbar.y - 144.0 - yamaar_ui::studio::MASTER_H)
        + 10.0;
    assert!(a.context_click(420.0, master_y));
    let e = a.menu_entries();
    let on = |t: &str| e.iter().find(|e| e.0 == t).unwrap().1;
    assert!(on("Rename"));
    assert!(!on("Duplicate track") && !on("Move up") && !on("Move down") && !on("Delete track"));
    assert!(
        !on("Show automation lane") && !on("Minimize track"),
        "the Master has no lane and no compact row"
    );
}

#[test]
fn track_move_follows_the_folder_rules_and_clips_follow_tracks() {
    let mut a = StudioApp::new();
    assert_eq!(names(&a)[..4], ["Drums", "Kick", "Snare & Hats", "Bass"]);
    let bass_row = clip_row_of(&a, "Bassline");
    assert_eq!(bass_row, 3);
    // Bass (top level) moves up past a child of the Drums folder and joins that folder
    let (x, y) = header_xy(&a, 3);
    assert!(a.context_click(x, y));
    choose(&mut a, "Move up");
    assert_eq!(names(&a)[..4], ["Drums", "Kick", "Bass", "Snare & Hats"]);
    assert_eq!(a.studio.tracks[2].parent, Some(0));
    assert!(
        a.studio.tracks[2].header.parent_colour.is_some(),
        "indented like a folder child"
    );
    assert_eq!(clip_row_of(&a, "Bassline"), 2, "its clips moved with it");
    assert!(a.undo());
    assert_eq!(names(&a)[..4], ["Drums", "Kick", "Snare & Hats", "Bass"]);
    assert_eq!(a.studio.tracks[3].parent, None);
    assert_eq!(clip_row_of(&a, "Bassline"), 3);

    // a folder moves down together with its children
    let (x, y) = header_xy(&a, 0);
    assert!(a.context_click(x, y));
    choose(&mut a, "Move down");
    assert_eq!(names(&a)[..4], ["Bass", "Drums", "Kick", "Snare & Hats"]);
    assert_eq!(
        (a.studio.tracks[2].parent, a.studio.tracks[3].parent),
        (Some(1), Some(1))
    );
    // the first track cannot move further up; the Master never moves
    let (x, y) = header_xy(&a, 0);
    assert!(a.context_click(x, y));
    let n_undo = a.studio.header.can_undo;
    choose(&mut a, "Move up");
    assert_eq!(names(&a)[0], "Bass");
    assert_eq!(a.studio.tracks.last().unwrap().header.name, "Master");
    assert!(n_undo);
}

#[test]
fn track_duplicate_delete_colour_and_rename() {
    let mut a = StudioApp::new();
    let n_tracks = a.studio.tracks.len();
    let bass_clips = a.studio.clips.iter().filter(|c| c.row == 3).count();
    assert!(bass_clips > 0);
    let n_clips = a.studio.clips.len();
    let (x, y) = header_xy(&a, 3);
    assert!(a.context_click(x, y));
    choose(&mut a, "Duplicate track");
    assert_eq!(a.studio.tracks.len(), n_tracks + 1);
    assert_eq!(a.studio.tracks[4].header.name, "Bass Copy");
    assert!(a.studio.tracks[4].header.selected && !a.studio.tracks[3].header.selected);
    assert_eq!(
        a.studio.clips.iter().filter(|c| c.row == 4).count(),
        bass_clips,
        "the copy carries the clips"
    );
    assert_eq!(
        a.studio.clips.iter().filter(|c| c.row == 3).count(),
        bass_clips
    );
    assert_eq!(a.studio.clips.len(), n_clips + bass_clips);
    assert_ne!(a.studio.tracks[4].id, a.studio.tracks[3].id);
    assert!(a.undo());
    assert_eq!(a.studio.tracks.len(), n_tracks);
    assert_eq!(a.studio.clips.len(), n_clips);

    // Colour sub menu opens on hover, ticks the current colour, and sets the chosen one
    let (x, y) = header_xy(&a, 3);
    assert!(a.context_click(x, y));
    let col = a
        .menu_entries()
        .into_iter()
        .find(|e| e.0 == "Colour")
        .unwrap();
    assert!(a.mouse_move(col.2.x + 20.0, col.2.y + 10.0));
    let sub = a.submenu_entries();
    assert_eq!(sub.len(), 8);
    assert_eq!(sub[2].0, "Colour 3");
    assert!(a.mouse_down(sub[2].2.x + 10.0, sub[2].2.y + 10.0));
    assert_eq!(
        a.studio.tracks[3].header.colour,
        yamaar_ui::palette::TRACK_COLOURS[2]
    );
    assert!(a.menu_entries().is_empty());
    assert!(a.undo());
    assert_eq!(
        a.studio.tracks[3].header.colour,
        yamaar_ui::palette::TRACK_COLOURS[1],
        "Bass starts with colour 2"
    );

    // Rename through the prompt
    assert!(a.context_click(x, y));
    choose(&mut a, "Rename");
    assert_eq!(a.prompt_text(), Some("Bass"));
    for _ in 0..4 {
        a.key(yamaar_ui::app::AppKey::Backspace);
    }
    type_text(&mut a, "Sub Bass");
    a.key(yamaar_ui::app::AppKey::Enter);
    assert_eq!(a.studio.tracks[3].header.name, "Sub Bass");
    assert_eq!(a.studio.selected_track_name, "Sub Bass");

    // Delete: the track and its clips go; later rows shift up; children of a deleted folder become top level
    let lead_row = clip_row_of(&a, "Arp Lead");
    assert!(a.context_click(x, y));
    choose(&mut a, "Delete track");
    assert_eq!(a.studio.tracks.len(), n_tracks - 1);
    assert!(a.studio.clips.iter().all(|c| c.name != "Bassline"));
    assert_eq!(clip_row_of(&a, "Arp Lead"), lead_row - 1);
    let (fx, fy) = header_xy(&a, 0);
    assert!(a.context_click(fx, fy));
    choose(&mut a, "Delete track");
    assert_eq!(names(&a)[..2], ["Kick", "Snare & Hats"]);
    assert!(a.studio.tracks[..2]
        .iter()
        .all(|t| t.parent.is_none() && t.header.parent_colour.is_none()));
    assert!(a.undo() && a.undo());
    assert_eq!(a.studio.tracks.len(), n_tracks);
}

fn pick_menu(a: &mut StudioApp, text: &str) {
    let e = a
        .menu_entries()
        .into_iter()
        .find(|e| e.0 == text)
        .unwrap_or_else(|| panic!("no {text}"));
    assert!(a.mouse_down(e.2.x + 10.0, e.2.y + 10.0));
}

fn row_y(a: &StudioApp, row: usize) -> f32 {
    yamaar_ui::studio::arrangement_rows(&a.studio)[row].y + 144.0 - a.studio.nav.scroll_y.floor()
}

fn track_row(a: &StudioApp, name: &str) -> usize {
    a.studio
        .tracks
        .iter()
        .position(|t| t.header.name == name)
        .unwrap_or_else(|| panic!("no track {name}"))
}

#[test]
fn minimize_and_collapse_make_compact_rows_and_hide_children() {
    let mut a = StudioApp::new();
    let bass = track_row(&a, "Bass");
    let h0 = a.studio.tracks[bass].height;
    let (x, y) = (420.0, row_y(&a, bass) + 20.0);
    assert!(a.context_click(x, y));
    pick_menu(&mut a, "Minimize track");
    let rows = yamaar_ui::studio::arrangement_rows(&a.studio);
    assert_eq!(rows[bass].height, 28.0);
    assert!(a.undo());
    assert_eq!(
        yamaar_ui::studio::arrangement_rows(&a.studio)[bass].height,
        h0
    );
    // a collapsed folder hides its children (rows and clips)
    let drums = track_row(&a, "Drums");
    assert!(a.context_click(x, row_y(&a, drums) + 20.0));
    pick_menu(&mut a, "Collapse folder");
    let rows = yamaar_ui::studio::arrangement_rows(&a.studio);
    let kids: Vec<usize> = (0..a.studio.tracks.len())
        .filter(|&i| a.studio.tracks[i].parent == Some(drums))
        .collect();
    assert!(!kids.is_empty() && kids.iter().all(|&k| rows[k].height == 0.0));
    assert!(a.studio.tracks[drums].lane.collapsed);
    // a compact row still has working M / S buttons
    assert!(a.undo());
    assert!(!a.studio.tracks[drums].lane.collapsed);
}

#[test]
fn header_bottom_edge_resizes_the_track_with_undo() {
    let mut a = StudioApp::new();
    let r = track_row(&a, "Bass");
    let h0 = a.studio.tracks[r].height;
    let y = row_y(&a, r) + h0 - 2.0;
    assert!(a.mouse_down(420.0, y));
    a.mouse_drag(420.0, y + 30.0);
    a.mouse_up();
    assert_eq!(a.studio.tracks[r].height, (h0 + 30.0).min(200.0));
    assert!(a.undo());
    assert_eq!(a.studio.tracks[r].height, h0);
    // clamps to 44..200
    let y = row_y(&a, r) + h0 - 2.0;
    assert!(a.mouse_down(420.0, y));
    a.mouse_drag(420.0, y - 500.0);
    a.mouse_up();
    assert_eq!(a.studio.tracks[r].height, 44.0);
}

#[test]
fn icon_panel_sets_the_track_icon() {
    let mut a = StudioApp::new();
    let r = track_row(&a, "Bass");
    assert!(a.context_click(420.0, row_y(&a, r) + 20.0));
    pick_menu(&mut a, "Choose Track Icon...");
    // cell 0 (Audio) → cell 4 (Effects)
    assert!(a.mouse_down(560.0 + 20.0 + 10.0, 285.0 + 54.0 + 10.0));
    assert_eq!(
        a.studio.tracks[r].header.icon,
        Some(yamaar_ui::glyphs::Glyph::Audio)
    );
    assert!(a.context_click(420.0, row_y(&a, r) + 20.0));
    pick_menu(&mut a, "Choose Track Icon...");
    assert!(a.mouse_down(560.0 + 20.0 + 108.0 + 10.0, 285.0 + 54.0 + 74.0 + 10.0));
    assert_eq!(
        a.studio.tracks[r].header.icon,
        Some(yamaar_ui::glyphs::Glyph::Effects)
    );
    assert!(a.undo());
    assert_eq!(
        a.studio.tracks[r].header.icon,
        Some(yamaar_ui::glyphs::Glyph::Audio)
    );
    // clicking outside closes the panel without a change
    assert!(a.context_click(420.0, row_y(&a, r) + 20.0));
    pick_menu(&mut a, "Choose Track Icon...");
    a.mouse_down(5.0, 5.0);
    assert!(!a.icon_panel_open());
    assert_eq!(
        a.studio.tracks[r].header.icon,
        Some(yamaar_ui::glyphs::Glyph::Audio)
    );
}

#[test]
fn automation_lane_points_add_drag_delete_with_undo() {
    let mut a = StudioApp::new();
    let r = track_row(&a, "Bass");
    assert!(a.context_click(420.0, row_y(&a, r) + 20.0));
    pick_menu(&mut a, "Show automation lane");
    let rows = yamaar_ui::studio::arrangement_rows(&a.studio);
    assert_eq!(rows[r].height, rows[r].base_h + 56.0);
    // a double click inside the lane adds a point
    let g = yamaar_ui::studio::nav_geometry();
    let (px, py) = (
        g.hbar.x + 120.0,
        144.0 + rows[r].y - a.studio.nav.scroll_y.floor() + rows[r].base_h + 28.0,
    );
    assert!(a.double_click(px, py));
    assert_eq!(a.studio.tracks[r].lane.points().len(), 1);
    let b0 = a.studio.tracks[r].lane.points()[0].beat;
    // drag it to the right and up
    let rows = yamaar_ui::studio::arrangement_rows(&a.studio);
    let (ax, ay) = {
        let p0 = a.studio.tracks[r].lane.points()[0];
        let (x, y) = yamaar_ui::arrangement::auto_pos(&a.studio.view, &rows[r], p0.beat, p0.value);
        (x + g.hbar.x, y + 144.0)
    };
    assert!(a.mouse_down(ax, ay));
    a.mouse_drag(ax + 80.0, ay - 10.0);
    a.mouse_up();
    assert!(a.studio.tracks[r].lane.points()[0].beat > b0);
    // Delete removes the selected point; undo brings it back
    assert!(a.key(yamaar_ui::app::AppKey::Delete) || a.studio.tracks[r].lane.points().is_empty());
    assert!(a.studio.tracks[r].lane.points().is_empty());
    assert!(a.undo());
    assert_eq!(a.studio.tracks[r].lane.points().len(), 1);
    // switching to Pan keeps a separate point list
    assert!(a.context_click(420.0, row_y(&a, r) + 20.0));
    let e = a
        .menu_entries()
        .into_iter()
        .find(|e| e.0 == "Automation")
        .unwrap();
    a.mouse_move(e.2.x + 20.0, e.2.y + 10.0);
    let sub = a.submenu_entries();
    let pan = sub.iter().find(|s| s.0 == "Create Pan Automation").unwrap();
    assert!(a.mouse_down(pan.2.x + 10.0, pan.2.y + 10.0));
    // "Create Pan Automation" (`createAutomation`): the lane starts with one point at beat 0, the pan knob's value
    assert_eq!(a.studio.tracks[r].lane.points().len(), 1);
    assert_eq!(a.studio.tracks[r].lane.points()[0].beat, 0.0);
    assert!(a
        .studio
        .status_message
        .contains("Pan automation created for"));
}

struct FakeFiles;
impl yamaar_ui::browser::BrowserSource for FakeFiles {
    fn list(&self, section: usize, folder: Option<&str>) -> Option<yamaar_ui::browser::Listing> {
        use yamaar_ui::browser::{BrowserItem, Listing};
        let items = match (section, folder) {
            (6, None) => vec![
                BrowserItem::new("folder", "Loops", "Folder", "/d/Loops"),
                BrowserItem::new("sample", "Kick One.wav", "WAV  10 KB", "/d/Kick One.wav"),
                BrowserItem::new("sample", "Snare.wav", "WAV  9 KB", "/d/Snare.wav"),
            ],
            (6, Some("/d/Loops")) => vec![BrowserItem::new(
                "sample",
                "Funk Loop.wav",
                "WAV  1.0 MB",
                "/d/Loops/Funk Loop.wav",
            )],
            _ => return None,
        };
        Some(Listing {
            items,
            hint: String::new(),
        })
    }
    fn audio_seconds(&self, _key: &str) -> Option<f64> {
        Some(2.0)
    }
}

fn side_chip(i: usize, open: Option<usize>) -> (f32, f32) {
    let lay = yamaar_ui::browser::BrowserLayout::new(
        yamaar_gfx::Rect::new(0.0, 52.0, 320.0, 900.0 - 52.0 - 24.0),
        open,
    );
    (lay.chips[i].x + 40.0, lay.chips[i].y + 10.0)
}

#[test]
fn browser_accordion_search_folders_and_selection() {
    let mut a = StudioApp::new();
    // these tests were written against the expanded Preview Player (the layout they click through)
    a.studio.browser.player.expanded = true;
    a.set_browser_source(Box::new(FakeFiles));
    assert!(a.studio.browser.open.is_none());
    // open Instruments: the built-in synth is listed; clicking again closes it
    let (x, y) = side_chip(2, None);
    assert!(a.mouse_down(x, y));
    assert_eq!(a.studio.browser.open, Some(2));
    assert_eq!(a.studio.browser.rows.len(), 1);
    assert_eq!(
        a.studio.browser.rows[0].kind, "group",
        "the built-in synth sits in a Built-in group"
    );
    let l = yamaar_ui::browser::BrowserLayout::new(
        yamaar_gfx::Rect::new(0.0, 52.0, 320.0, 824.0),
        Some(2),
    )
    .list
    .unwrap();
    assert!(
        a.mouse_down(l.x + 40.0, l.y + 10.0),
        "clicking the group opens it"
    );
    assert_eq!(a.studio.browser.rows.len(), 2);
    assert_eq!(a.studio.browser.rows[1].name, "Nebula Synth");
    let (x, y) = side_chip(2, Some(2));
    assert!(a.mouse_down(x, y));
    assert!(a.studio.browser.open.is_none() && a.studio.browser.rows.is_empty());
    // Effects lists the built-ins in a Built-in group: the group opens in place with a click, showing the five
    let (x, y) = side_chip(3, None);
    a.mouse_down(x, y);
    assert_eq!(a.studio.browser.rows.len(), 1);
    assert_eq!(a.studio.browser.rows[0].kind, "group");
    let l = yamaar_ui::browser::BrowserLayout::new(
        yamaar_gfx::Rect::new(0.0, 52.0, 320.0, 824.0),
        Some(3),
    )
    .list
    .unwrap();
    assert!(a.mouse_down(l.x + 40.0, l.y + 10.0));
    assert_eq!(a.studio.browser.rows.len(), 6);
    assert_eq!(a.studio.browser.rows[1].depth, 1);
    // the search filters them, reading inside the group (the search does not need it open)
    let lay = yamaar_ui::browser::BrowserLayout::new(
        yamaar_gfx::Rect::new(0.0, 52.0, 320.0, 824.0),
        Some(3),
    );
    a.mouse_down(lay.search.x + 60.0, lay.search.y + 10.0);
    for ch in "comp".chars() {
        assert!(a.text_input(ch));
    }
    assert_eq!(a.studio.browser.rows.len(), 1);
    assert_eq!(a.studio.browser.rows[0].name, "Compressor");
    for _ in 0..4 {
        a.key(yamaar_ui::app::AppKey::Backspace);
    }
    assert_eq!(a.studio.browser.rows.len(), 6);
    a.key(yamaar_ui::app::AppKey::Escape);
    assert!(!a.studio.browser.search_focus);
    // Desktop (host list): a folder opens in place and shows its children one level deeper
    let (x, y) = side_chip(6, Some(3));
    a.mouse_down(x, y);
    assert_eq!(a.studio.browser.rows.len(), 3);
    let lay = yamaar_ui::browser::BrowserLayout::new(
        yamaar_gfx::Rect::new(0.0, 52.0, 320.0, 824.0),
        Some(6),
    );
    let l = lay.list.unwrap();
    assert!(a.mouse_down(l.x + 40.0, l.y + 10.0)); // the "Loops" folder
    assert_eq!(a.studio.browser.rows.len(), 4);
    assert_eq!(a.studio.browser.rows[1].depth, 1);
    assert!(a.mouse_down(l.x + 40.0, l.y + 10.0)); // closes again
    assert_eq!(a.studio.browser.rows.len(), 3);
    // selection + wheel clamp
    assert!(a.mouse_down(l.x + 40.0, l.y + 38.0 + 10.0));
    assert_eq!(a.studio.browser.selected, Some(1));
    assert!(
        !a.wheel(l.x + 40.0, l.y + 20.0, 0.0, 5.0),
        "three rows fit: nothing to scroll"
    );
}

#[test]
fn dropping_an_audio_file_on_an_audio_track_adds_a_clip_with_the_file_length() {
    let mut a = StudioApp::new();
    a.set_browser_source(Box::new(FakeFiles));
    let (x, y) = side_chip(6, None);
    a.mouse_down(x, y);
    let lay = yamaar_ui::browser::BrowserLayout::new(
        yamaar_gfx::Rect::new(0.0, 52.0, 320.0, 824.0),
        Some(6),
    );
    let l = lay.list.unwrap();
    let before = a.studio.clips.len();
    let kick = track_row(&a, "Kick");
    let g = yamaar_ui::studio::nav_geometry();
    let ty = row_y(&a, kick) + 20.0;
    // press on "Kick One.wav" (row 1), drag over the Kick lane, release at beat ~6
    assert!(a.mouse_down(l.x + 60.0, l.y + 38.0 + 10.0));
    a.mouse_drag(l.x + 100.0, l.y + 80.0);
    assert!(a.studio.browser.drag.is_some());
    let dx = g.hbar.x + 6.0 * a.studio.view.ppb as f32;
    a.mouse_drag(dx, ty);
    a.mouse_up_at(Some((dx, ty)));
    assert!(a.studio.browser.drag.is_none());
    assert_eq!(a.studio.clips.len(), before + 1);
    let c = a.studio.clips.last().unwrap();
    assert_eq!(c.row, kick);
    assert_eq!(c.name, "Kick One");
    assert_eq!(c.source.as_deref(), Some("/d/Kick One.wav"));
    assert!(
        (c.length - 2.0 * 124.0 / 60.0).abs() < 1e-9,
        "2 s at 124 BPM"
    );
    assert!((c.start - 6.0).abs() < 1.0);
    assert!(a.undo());
    assert_eq!(a.studio.clips.len(), before);
    // a MIDI track refuses the drop
    let bass = track_row(&a, "Lead Synth");
    let ty = row_y(&a, bass) + 20.0;
    a.tick(1.0); // not a double click
    a.mouse_down(l.x + 60.0, l.y + 38.0 + 10.0);
    a.mouse_drag(dx, ty);
    a.mouse_up_at(Some((dx, ty)));
    assert_eq!(a.studio.clips.len(), before);
    assert!(a.studio.status_message.contains("audio track"));
}

#[test]
fn double_clicking_an_audio_row_adds_it_at_the_playhead() {
    let mut a = StudioApp::new();
    a.set_browser_source(Box::new(FakeFiles));
    let (x, y) = side_chip(6, None);
    a.mouse_down(x, y);
    let lay = yamaar_ui::browser::BrowserLayout::new(
        yamaar_gfx::Rect::new(0.0, 52.0, 320.0, 824.0),
        Some(6),
    );
    let l = lay.list.unwrap();
    let before = a.studio.clips.len();
    a.tick(1.0);
    a.mouse_down(l.x + 60.0, l.y + 38.0 * 2.0 + 10.0);
    a.mouse_up();
    a.tick(0.1);
    a.mouse_down(l.x + 60.0, l.y + 38.0 * 2.0 + 10.0);
    a.mouse_up();
    assert_eq!(a.studio.clips.len(), before + 1);
    assert_eq!(a.studio.clips.last().unwrap().name, "Snare");
}

#[test]
fn preview_player_follows_selection_and_buttons() {
    use yamaar_ui::browser::{BrowserLayout, PlayerState, PreviewRequest};
    let mut a = StudioApp::new();
    // these tests were written against the expanded Preview Player (the layout they click through)
    a.studio.browser.player.expanded = true;
    a.set_browser_source(Box::new(FakeFiles));
    let (x, y) = side_chip(6, None);
    a.mouse_down(x, y);
    let area = yamaar_gfx::Rect::new(0.0, 52.0, 320.0, 824.0);
    let lay = BrowserLayout::new(area, Some(6));
    let l = lay.list.unwrap();
    // selecting a sample starts its preview
    a.tick(1.0);
    assert!(a.mouse_down(l.x + 60.0, l.y + 38.0 + 10.0));
    a.mouse_up();
    assert_eq!(
        a.preview_requests.pop(),
        Some(PreviewRequest::Play("/d/Kick One.wav".into()))
    );
    assert_eq!(a.studio.browser.player.state, PlayerState::Playing);
    assert!(a.studio.browser.player.info().starts_with("Kick One.wav"));
    // the host reports progress
    assert!(a.set_preview_state(PlayerState::Playing, 0.5));
    assert!(a.studio.browser.player.info().contains("0:01 / 0:02"));
    // Play button pauses, then resumes; Stop stops
    let (play, stop, _, vol) = yamaar_ui::browser::player_buttons_ex(lay.player);
    a.tick(1.0);
    a.mouse_down(play.x + 5.0, play.y + 5.0);
    assert_eq!(a.preview_requests.pop(), Some(PreviewRequest::Pause));
    a.tick(1.0);
    a.mouse_down(play.x + 5.0, play.y + 5.0);
    assert_eq!(a.preview_requests.pop(), Some(PreviewRequest::Resume));
    a.tick(1.0);
    a.mouse_down(stop.x + 5.0, stop.y + 5.0);
    assert_eq!(a.preview_requests.pop(), Some(PreviewRequest::Stop));
    assert_eq!(a.studio.browser.player.state, PlayerState::Idle);
    // the volume slider
    a.mouse_down(
        vol.x + 2.0 + yamaar_ui::sidebar::LOOP_SPAN * 0.5,
        vol.y + 5.0,
    );
    a.mouse_up();
    assert!(
        matches!(a.preview_requests.pop(), Some(PreviewRequest::Volume(v)) if (v - 0.5).abs() < 0.02)
    );
}

struct Folders(std::cell::RefCell<Vec<String>>);
impl yamaar_ui::browser::BrowserSource for Folders {
    fn list(&self, _s: usize, _f: Option<&str>) -> Option<yamaar_ui::browser::Listing> {
        None
    }
    fn sample_folders(&self) -> Vec<String> {
        self.0.borrow().clone()
    }
    fn add_folder(&self, path: &str, _files: bool) -> Result<String, String> {
        if path.is_empty() {
            return Err("Type a folder path first.".into());
        }
        self.0.borrow_mut().push(path.to_string());
        Ok(format!("Added sample folder {path}."))
    }
    fn remove_folder(&self, path: &str, _files: bool) {
        self.0.borrow_mut().retain(|p| p != path);
    }
}

#[test]
fn browser_settings_add_and_remove_sample_folders() {
    use yamaar_ui::browser::{BrowserLayout, SettingsLayout, SETTINGS};
    let mut a = StudioApp::new();
    // these tests were written against the expanded Preview Player (the layout they click through)
    a.studio.browser.player.expanded = true;
    a.set_browser_source(Box::new(Folders(Default::default())));
    let (x, y) = side_chip(SETTINGS, None);
    a.mouse_down(x, y);
    assert_eq!(a.studio.browser.open, Some(SETTINGS));
    let l = BrowserLayout::new(
        yamaar_gfx::Rect::new(0.0, 52.0, 320.0, 824.0),
        Some(SETTINGS),
    )
    .list
    .unwrap();
    let sl = SettingsLayout::new(l);
    a.tick(1.0);
    a.mouse_down(sl.field.x + 20.0, sl.field.y + 10.0);
    for ch in "/music/loops".chars() {
        a.text_input(ch);
    }
    a.tick(1.0);
    a.mouse_down(sl.add_samples.x + 5.0, sl.add_samples.y + 5.0);
    assert_eq!(
        a.studio.browser.folders,
        vec![("/music/loops".to_string(), false)]
    );
    assert!(a.studio.status_message.starts_with("Added sample folder"));
    // select it and remove it
    a.tick(1.0);
    a.mouse_down(sl.list.x + 20.0, sl.list.y + 5.0);
    assert_eq!(a.studio.browser.folder_sel, Some(0));
    a.tick(1.0);
    a.mouse_down(sl.remove.x + 5.0, sl.remove.y + 5.0);
    assert!(a.studio.browser.folders.is_empty());
}

struct Favs(std::cell::RefCell<Vec<yamaar_ui::browser::BrowserItem>>);
impl yamaar_ui::browser::BrowserSource for Favs {
    fn list(&self, section: usize, _f: Option<&str>) -> Option<yamaar_ui::browser::Listing> {
        use yamaar_ui::browser::{BrowserItem, Listing};
        (section == 6).then(|| Listing {
            items: vec![
                BrowserItem::new("sample", "Kick.wav", "WAV", "/d/Kick.wav"),
                BrowserItem::new("folder", "Loops", "Folder", "/d/Loops"),
            ],
            hint: String::new(),
        })
    }
    fn favorites(&self) -> Vec<yamaar_ui::browser::BrowserItem> {
        self.0.borrow().clone()
    }
    fn set_favorite(&self, it: &yamaar_ui::browser::BrowserItem, on: bool) {
        let mut v = self.0.borrow_mut();
        v.retain(|f| !(f.kind == it.kind && f.key == it.key));
        if on {
            v.push(it.clone());
        }
    }
}

#[test]
fn browser_stars_favorites_and_row_menu() {
    use yamaar_ui::browser::BrowserLayout;
    let area = yamaar_gfx::Rect::new(0.0, 52.0, 320.0, 824.0);
    let mut a = StudioApp::new();
    // these tests were written against the expanded Preview Player (the layout they click through)
    a.studio.browser.player.expanded = true;
    a.set_browser_source(Box::new(Favs(Default::default())));
    // Favorites starts empty with the original hint
    let (x, y) = side_chip(1, None);
    a.mouse_down(x, y);
    assert!(
        a.studio.browser.rows.is_empty() && a.studio.browser.hint.starts_with("No favorites yet")
    );
    // Desktop: click the star of the first row
    let (x, y) = side_chip(6, Some(1));
    a.mouse_down(x, y);
    let l = BrowserLayout::new(area, Some(6)).list.unwrap();
    a.tick(1.0);
    assert!(a.mouse_down(l.right() - 18.0, l.y + 19.0));
    assert!(a.studio.browser.rows[0].favorite && !a.studio.browser.rows[1].favorite);
    assert!(
        a.preview_requests.is_empty(),
        "the star does not start a preview"
    );
    // the Favorites category now lists it
    let (x, y) = side_chip(1, Some(6));
    a.mouse_down(x, y);
    assert_eq!(a.studio.browser.rows.len(), 1);
    assert_eq!(a.studio.browser.rows[0].name, "Kick.wav");
    // right-click menu on the favourite: Preview / Add to project / Remove from Favorites
    let l = BrowserLayout::new(area, Some(1)).list.unwrap();
    assert!(a.context_click(l.x + 40.0, l.y + 10.0));
    let names: Vec<_> = a.menu_entries().into_iter().map(|e| e.0).collect();
    assert_eq!(
        names,
        ["Preview", "Add to project", "Remove from Favorites"]
    );
    let e = a
        .menu_entries()
        .into_iter()
        .find(|e| e.0 == "Remove from Favorites")
        .unwrap();
    assert!(a.mouse_down(e.2.x + 10.0, e.2.y + 10.0));
    assert!(a.studio.browser.rows.is_empty());
    // folders get Open and Add to Favorites
    let (x, y) = side_chip(6, Some(1));
    a.mouse_down(x, y);
    let l = BrowserLayout::new(area, Some(6)).list.unwrap();
    assert!(a.context_click(l.x + 40.0, l.y + 38.0 + 10.0));
    let names: Vec<_> = a.menu_entries().into_iter().map(|e| e.0).collect();
    assert_eq!(names, ["Open", "Add to Favorites"]);
}

#[test]
fn templates_are_listed() {
    let mut a = StudioApp::new();
    let (x, y) = side_chip(8, None);
    a.mouse_down(x, y);
    let names: Vec<_> = a
        .studio
        .browser
        .rows
        .iter()
        .map(|r| r.name.as_str())
        .collect();
    assert_eq!(
        names,
        [
            "Empty Project",
            "Beat Making",
            "Music Production",
            "Recording",
            "Mixing and Mastering",
            "MIDI Production"
        ]
    );
    let l = yamaar_ui::browser::BrowserLayout::new(
        yamaar_gfx::Rect::new(0.0, 52.0, 320.0, 824.0),
        Some(8),
    )
    .list
    .unwrap();
    a.tick(1.0);
    a.mouse_down(l.x + 40.0, l.y + 10.0);
    a.mouse_up();
    a.tick(0.1);
    a.mouse_down(l.x + 40.0, l.y + 10.0);
    assert!(a.studio.status_message.contains("Empty Project"));
}

struct FakeMidi;
impl yamaar_ui::browser::BrowserSource for FakeMidi {
    fn list(&self, section: usize, folder: Option<&str>) -> Option<yamaar_ui::browser::Listing> {
        use yamaar_ui::browser::{BrowserItem, Listing};
        match (section, folder) {
            (6, None) => Some(Listing {
                items: vec![
                    BrowserItem::new("file", "groove.mid", "MIDI", "/d/groove.mid"),
                    BrowserItem::new("file", "bad.mid", "MIDI", "/d/bad.mid"),
                ],
                hint: String::new(),
            }),
            _ => None,
        }
    }
    fn read_midi(&self, key: &str) -> Result<Vec<yamaar_ui::browser::MidiPart>, String> {
        if key.contains("bad") {
            return Err("\"bad\" is not a readable MIDI file.".into());
        }
        Ok(vec![
            yamaar_ui::browser::MidiPart {
                name: "Lead".into(),
                notes: vec![(60, 0.5, 0.0, 1.0), (64, 1.0, 5.0, 1.0)],
                end: 6.0,
            },
            yamaar_ui::browser::MidiPart {
                name: String::new(),
                notes: vec![(36, 0.8, 0.0, 0.5)],
                end: 0.5,
            },
        ])
    }
}

#[test]
fn double_clicking_a_midi_file_adds_one_track_per_part_before_master() {
    let mut a = StudioApp::new();
    a.set_browser_source(Box::new(FakeMidi));
    let (x, y) = side_chip(6, None);
    a.mouse_down(x, y);
    let lay = yamaar_ui::browser::BrowserLayout::new(
        yamaar_gfx::Rect::new(0.0, 52.0, 320.0, 824.0),
        Some(6),
    );
    let l = lay.list.unwrap();
    let tracks = a.studio.tracks.len();
    let clips = a.studio.clips.len();
    a.tick(1.0);
    a.mouse_down(l.x + 60.0, l.y + 10.0);
    a.mouse_up();
    a.tick(0.1);
    a.mouse_down(l.x + 60.0, l.y + 10.0);
    a.mouse_up();
    assert_eq!(a.studio.tracks.len(), tracks + 2);
    assert_eq!(a.studio.clips.len(), clips + 2);
    let n = a.studio.tracks.len();
    assert_eq!(
        a.studio.tracks[n - 1].kind,
        yamaar_ui::arrangement::RowKind::Master
    );
    assert_eq!(a.studio.tracks[n - 3].header.name, "Lead");
    assert_eq!(a.studio.tracks[n - 2].header.name, "groove 2");
    assert!(a.studio.tracks[n - 3].header.selected);
    let c = a.studio.clips.iter().find(|c| c.name == "Lead").unwrap();
    assert_eq!(c.row, n - 3);
    assert_eq!(c.length, 8.0); // 6 beats rounded up to two 4-beat bars
    assert_eq!(c.notes.len(), 2);
    assert!((c.notes[0].velocity - 0.5).abs() < 1e-6);
    // JUCE BrowserPanel.cpp:1005: "Imported <file name> as N MIDI track(s)."
    assert_eq!(
        a.studio.status_message,
        "Imported groove.mid as 2 MIDI track(s)."
    );
    assert!(a.undo());
    assert_eq!(a.studio.tracks.len(), tracks);
    assert_eq!(a.studio.clips.len(), clips);
}

#[test]
fn unreadable_midi_file_reports_and_changes_nothing() {
    let mut a = StudioApp::new();
    a.set_browser_source(Box::new(FakeMidi));
    let (x, y) = side_chip(6, None);
    a.mouse_down(x, y);
    let lay = yamaar_ui::browser::BrowserLayout::new(
        yamaar_gfx::Rect::new(0.0, 52.0, 320.0, 824.0),
        Some(6),
    );
    let l = lay.list.unwrap();
    let tracks = a.studio.tracks.len();
    a.tick(1.0);
    a.mouse_down(l.x + 60.0, l.y + 38.0 + 10.0);
    a.mouse_up();
    a.tick(0.1);
    a.mouse_down(l.x + 60.0, l.y + 38.0 + 10.0);
    a.mouse_up();
    assert_eq!(a.studio.tracks.len(), tracks);
    assert!(a.studio.status_message.contains("not a readable MIDI file"));
}

#[test]
fn dropping_a_midi_file_on_the_arrangement_imports_it() {
    let mut a = StudioApp::new();
    a.set_browser_source(Box::new(FakeMidi));
    let (x, y) = side_chip(6, None);
    a.mouse_down(x, y);
    let lay = yamaar_ui::browser::BrowserLayout::new(
        yamaar_gfx::Rect::new(0.0, 52.0, 320.0, 824.0),
        Some(6),
    );
    let l = lay.list.unwrap();
    let tracks = a.studio.tracks.len();
    a.tick(1.0);
    a.mouse_down(l.x + 60.0, l.y + 10.0);
    a.mouse_drag(700.0, 300.0);
    a.mouse_up_at(Some((700.0, 300.0)));
    assert_eq!(a.studio.tracks.len(), tracks + 2);
}

#[test]
fn template_rows_request_a_new_project() {
    use yamaar_ui::browser::ProjectRequest;
    let mut a = StudioApp::new();
    let (x, y) = side_chip(8, None);
    a.mouse_down(x, y);
    let lay = yamaar_ui::browser::BrowserLayout::new(
        yamaar_gfx::Rect::new(0.0, 52.0, 320.0, 824.0),
        Some(8),
    );
    let l = lay.list.unwrap();
    a.tick(1.0);
    for _ in 0..2 {
        a.mouse_down(l.x + 60.0, l.y + 38.0 + 10.0);
        a.mouse_up();
        a.tick(0.1);
    }
    assert_eq!(
        a.project_requests,
        vec![ProjectRequest::NewFromTemplate("Beat Making".into())]
    );
    assert!(a.studio.status_message.contains("Beat Making"));
}

#[test]
fn demo_row_requests_the_demo_project() {
    use yamaar_ui::browser::ProjectRequest;
    let mut a = StudioApp::new();
    let (x, y) = side_chip(9, None);
    a.mouse_down(x, y);
    let l = yamaar_ui::browser::BrowserLayout::new(
        yamaar_gfx::Rect::new(0.0, 52.0, 320.0, 824.0),
        Some(9),
    )
    .list
    .unwrap();
    a.tick(1.0);
    for _ in 0..2 {
        // the Projects list: header, four buttons, the "Demo" header, then the demo row (index 6)
        a.mouse_down(l.x + 60.0, l.y + 10.0 + 6.0 * 38.0);
        a.mouse_up();
        a.tick(0.1);
    }
    assert_eq!(a.project_requests, vec![ProjectRequest::OpenDemo]);
}

#[test]
fn double_clicking_a_built_in_effect_adds_an_insert_to_the_selected_track() {
    let mut a = StudioApp::new();
    let sel = a
        .studio
        .tracks
        .iter()
        .position(|t| t.kind != yamaar_ui::arrangement::RowKind::Folder)
        .unwrap();
    for (i, t) in a.studio.tracks.iter_mut().enumerate() {
        t.header.selected = i == sel;
    }
    let (x, y) = side_chip(3, None);
    a.mouse_down(x, y);
    let l = yamaar_ui::browser::BrowserLayout::new(
        yamaar_gfx::Rect::new(0.0, 52.0, 320.0, 824.0),
        Some(3),
    )
    .list
    .unwrap();
    a.tick(1.0);
    a.mouse_down(l.x + 40.0, l.y + 10.0); // the Built-in group opens: Parametric EQ, then Compressor, follow it
    a.tick(1.0);
    for _ in 0..2 {
        a.mouse_down(l.x + 60.0, l.y + 2.0 * 38.0 + 10.0); // Compressor, the third row
        a.mouse_up();
        a.tick(0.1);
    }
    assert_eq!(
        a.studio.tracks[sel].lane.inserts,
        vec!["compressor".to_string()]
    );
    assert!(a.studio.status_message.starts_with("Added Compressor"));
    assert!(a.undo());
    assert!(a.studio.tracks[sel].lane.inserts.is_empty());
    assert!(a.redo());
    // Campaign 9: no fixed limit; a 33rd and a 41st insert are accepted
    for _ in 1..40 {
        a.add_builtin_insert(sel, "eq").unwrap();
    }
    assert_eq!(a.studio.tracks[sel].lane.inserts.len(), 40);
    a.add_builtin_insert(sel, "eq").unwrap();
    assert_eq!(a.studio.tracks[sel].lane.inserts.len(), 41);
    assert!(!a.studio.status_message.contains("insert slots"));
}

#[test]
fn insert_slot_menu_bypasses_moves_and_removes() {
    use yamaar_ui::mixer::STRIP_W;
    let mut a = StudioApp::new();
    a.studio.tracks[0].lane.inserts = vec!["eq".into(), "compressor".into()];
    // strip 0, slot 0 / 1 (strip-local y = slot top - mixer top)
    let slot = |i: f32| (325.0 + 40.0, 586.0 + 24.0 + i * 17.0 + 7.0);
    assert!(!a.context_click(slot(2.0).0, slot(2.0).1)); // empty slot: no menu
    assert!(a.context_click(slot(0.0).0, slot(0.0).1));
    pick_menu(&mut a, "Bypass");
    assert_eq!(a.studio.tracks[0].lane.insert_off, vec![true, false]);
    let (strips, _) = yamaar_ui::studio::mixer_strips(&a.studio);
    assert_eq!(strips[0].inserts[0].as_deref(), Some("Parametric EQ (off)"));
    assert!(a.context_click(slot(0.0).0, slot(0.0).1));
    pick_menu(&mut a, "Move Down");
    assert_eq!(a.studio.tracks[0].lane.inserts, ["compressor", "eq"]);
    assert_eq!(a.studio.tracks[0].lane.insert_off, vec![false, true]);
    assert!(a.context_click(slot(1.0).0, slot(1.0).1));
    pick_menu(&mut a, "Remove");
    assert_eq!(a.studio.tracks[0].lane.inserts, ["compressor"]);
    assert!(a.undo());
    assert_eq!(a.studio.tracks[0].lane.inserts, ["compressor", "eq"]);
    let _ = STRIP_W;
}

#[test]
fn device_tab_lists_adds_and_manages_the_inserts_of_the_selected_track() {
    use yamaar_ui::device::{add_button, quick_buttons, row_rects};
    let mut a = StudioApp::new();
    let zone = yamaar_ui::studio::lower_zone_rect();
    let sel = a
        .studio
        .tracks
        .iter()
        .position(|t| t.kind == yamaar_ui::arrangement::RowKind::Audio)
        .unwrap();
    for (i, t) in a.studio.tracks.iter_mut().enumerate() {
        t.header.selected = i == sel;
    }
    a.studio.open_page = 1;
    let at = |r: yamaar_gfx::Rect| (zone.x + r.x + r.w * 0.5, zone.y + r.y + r.h * 0.5);
    // + Add Effect -> Compressor, then Reverb
    for item in ["Compressor", "Reverb"] {
        let (x, y) = at(add_button(zone.w));
        assert!(a.mouse_down(x, y));
        pick_menu(&mut a, item);
    }
    let d = yamaar_ui::studio::device_state(&a.studio);
    assert_eq!(
        d.rows.iter().map(|r| r.name.as_str()).collect::<Vec<_>>(),
        ["Compressor", "Reverb"]
    );
    assert!(d.type_text.ends_with("2 effects"));
    let rects = row_rects(zone.w, &[false, false]);
    // Move the first down, bypass the (new) first, expand the second, power the second off, remove the first
    let (x, y) = at(rects[0].down);
    a.mouse_down(x, y);
    assert_eq!(a.studio.tracks[sel].lane.inserts, ["reverb", "compressor"]);
    let (x, y) = at(rects[0].bypass);
    a.mouse_down(x, y);
    assert_eq!(a.studio.tracks[sel].lane.insert_off, vec![true, false]);
    let (x, y) = at(rects[1].expand);
    a.mouse_down(x, y);
    assert!(a.studio.device_expanded[1]);
    let rects = row_rects(zone.w, &[false, true]);
    let (x, y) = at(rects[1].power);
    a.mouse_down(x, y);
    assert_eq!(a.studio.tracks[sel].lane.insert_disabled, vec![false, true]);
    let (x, y) = at(rects[0].remove);
    a.mouse_down(x, y);
    assert_eq!(a.studio.tracks[sel].lane.inserts, ["compressor"]);
    assert!(
        a.studio.device_expanded[0],
        "the expanded flag follows its row"
    );
    // Edit opens the Plugins tab, a quick button the MIDI editor
    let rects = row_rects(zone.w, &[true]);
    let (x, y) = at(rects[0].edit);
    a.mouse_down(x, y);
    assert_eq!(a.studio.open_page, 3);
    a.studio.open_page = 1;
    let (x, y) = at(quick_buttons(zone.h)[0]);
    a.mouse_down(x, y);
    assert_eq!(a.studio.open_page, 2);
}

fn plugins_app(tags: &[&str]) -> (StudioApp, usize, yamaar_gfx::Rect) {
    let mut a = StudioApp::new();
    let sel = a
        .studio
        .tracks
        .iter()
        .position(|t| t.kind == yamaar_ui::arrangement::RowKind::Audio)
        .unwrap();
    for (i, t) in a.studio.tracks.iter_mut().enumerate() {
        t.header.selected = i == sel;
    }
    a.studio.tracks[sel].lane.inserts = tags.iter().map(|s| s.to_string()).collect();
    a.studio.open_page = 3;
    (a, sel, yamaar_ui::studio::lower_zone_rect())
}

#[test]
fn plugins_tab_knobs_drag_reset_and_undo() {
    use yamaar_ui::fxeditor::{editor_layout, format_param};
    use yamaar_ui::plugins::editor_rect;
    let (mut a, sel, zone) = plugins_app(&["compressor"]);
    let lay = editor_layout(editor_rect(zone.w, zone.h), "compressor", 1);
    let (p, r) = lay.knobs[1]; // Ratio
    assert_eq!(p, 1);
    let (x, y) = (zone.x + r.x + r.w * 0.5, zone.y + r.y + r.h * 0.5);
    let before = a.studio.tracks[sel].lane.params_of(0)[1];
    a.mouse_down(x, y);
    a.mouse_drag(x, y - 55.0); // up 55 px = +0.25
    a.mouse_up();
    let after = a.studio.tracks[sel].lane.params_of(0)[1];
    assert!((after - before - 0.25).abs() < 1e-4, "{before} -> {after}");
    assert!(format_param("compressor", 1, after).ends_with(":1"));
    assert!(a.undo());
    assert!((a.studio.tracks[sel].lane.params_of(0)[1] - before).abs() < 1e-6);
    assert!(a.redo());
    // double click: back to the default
    a.tick(1.0);
    a.mouse_down(x, y);
    a.mouse_up();
    a.tick(0.1);
    a.mouse_down(x, y);
    a.mouse_up();
    assert!((a.studio.tracks[sel].lane.params_of(0)[1] - before).abs() < 1e-6);
}

#[test]
fn plugins_tab_eq_nodes_bands_and_wheel() {
    use yamaar_ui::fxeditor::{editor_layout, eq_node};
    use yamaar_ui::plugins::editor_rect;
    let (mut a, sel, zone) = plugins_app(&["eq"]);
    let lay = editor_layout(editor_rect(zone.w, zone.h), "eq", 1);
    let graph = yamaar_gfx::Rect::new(
        zone.x + lay.graph.x,
        zone.y + lay.graph.y,
        lay.graph.w,
        lay.graph.h,
    );
    // band buttons
    let b3 = lay.band_buttons[2];
    a.mouse_down(zone.x + b3.x + 5.0, zone.y + b3.y + 5.0);
    a.mouse_up();
    assert_eq!(a.studio.eq_band, 2);
    // drag band 1 (index 0) node up-right
    let n = eq_node(graph, &a.studio.tracks[sel].lane.params_of(0), 0);
    let before = a.studio.tracks[sel].lane.params_of(0);
    a.mouse_down(n.x, n.y);
    assert_eq!(a.studio.eq_band, 0);
    a.mouse_drag(n.x + 60.0, n.y - 30.0);
    a.mouse_up();
    let after = a.studio.tracks[sel].lane.params_of(0);
    assert!(after[0] > before[0] && after[1] > before[1]);
    // wheel changes the Q of the selected band
    let q0 = a.studio.tracks[sel].lane.params_of(0)[2];
    assert!(a.wheel(graph.x + 100.0, graph.y + 40.0, 0.0, -2.0));
    assert!(a.studio.tracks[sel].lane.params_of(0)[2] > q0);
}

#[test]
fn plugins_tab_cards_select_and_manage() {
    use yamaar_ui::plugins::card_rects;
    let (mut a, sel, zone) = plugins_app(&["eq", "reverb"]);
    let cr = card_rects(2);
    let at = |r: yamaar_gfx::Rect| (zone.x + r.x + r.w * 0.5, zone.y + r.y + r.h * 0.5);
    let (x, y) = at(cr[1].card);
    // pick a spot on the card body, away from the buttons
    a.mouse_down(zone.x + cr[1].card.x + 30.0, y - 20.0);
    assert_eq!(a.studio.plugin_sel, 1);
    let d = yamaar_ui::studio::plugins_state(&a.studio);
    assert_eq!(d.editor.as_ref().unwrap().1, "reverb");
    let _ = x;
    let (bx, by) = at(cr[1].bypass);
    a.mouse_down(bx, by);
    assert_eq!(a.studio.tracks[sel].lane.insert_off, vec![false, true]);
    let (rx, ry) = at(cr[0].remove);
    a.mouse_down(rx, ry);
    assert_eq!(a.studio.tracks[sel].lane.inserts, ["reverb"]);
    assert_eq!(a.studio.plugin_sel, 0);
    assert_eq!(a.studio.tracks[sel].lane.insert_params.len(), 1);
}

fn rack_app() -> (StudioApp, yamaar_gfx::Rect) {
    let mut a = StudioApp::new();
    a.studio.open_page = 5;
    (a, yamaar_ui::studio::lower_zone_rect())
}

fn cell(z: yamaar_gfx::Rect, row: usize, k: usize) -> (f32, f32) {
    (
        z.x + yamaar_ui::beatstation::CONTROLS_W + k as f32 * yamaar_ui::beatstation::CELL_W + 10.0,
        z.y + yamaar_ui::beatstation::row_y(row) + 14.0,
    )
}

#[test]
fn beat_station_steps_toggle_paint_and_undo() {
    let (mut a, z) = rack_app();
    let ch = a.studio.rack.channels[1].id; // Snare: empty row
    let (x, y) = cell(z, 1, 2);
    a.mouse_down(x, y);
    a.mouse_up();
    assert_eq!(a.studio.rack.step(ch, 2), (true, 100));
    // click again turns it off
    a.mouse_down(x, y);
    a.mouse_up();
    assert!(!a.studio.rack.step(ch, 2).0);
    // drag across five cells paints them on in one undo step
    let (x0, y0) = cell(z, 1, 5);
    a.mouse_down(x0, y0);
    for k in 6..10 {
        let (xk, yk) = cell(z, 1, k);
        a.mouse_drag(xk, yk);
    }
    a.mouse_up();
    assert!((5..10).all(|k| a.studio.rack.step(ch, k).0));
    assert!(a.undo());
    assert!((5..10).all(|k| !a.studio.rack.step(ch, k).0));
    assert!(a.redo());
    assert!((5..10).all(|k| a.studio.rack.step(ch, k).0));
}

#[test]
fn beat_station_velocity_lane_mute_solo_and_knobs() {
    use yamaar_ui::beatstation as bs;
    let (mut a, z) = rack_app();
    // velocity of the selected channel's step 0 (Kick, on) from the lane
    let lane = bs::lane_area(z.w, z.h);
    let ch = a.studio.rack.channels[0].id;
    a.mouse_down(z.x + lane.x + 10.0, z.y + lane.y + lane.h * 0.5);
    a.mouse_up();
    let v = a.studio.rack.step(ch, 0).1;
    assert!((55..72).contains(&v), "{v}");
    assert_eq!(a.studio.rack.selected_step, Some(0));
    // mute and solo buttons
    let m = bs::mute_btn(0);
    a.mouse_down(z.x + m.x + 4.0, z.y + m.y + 4.0);
    a.mouse_up();
    assert!(a.studio.rack.channels[0].mute);
    let s = bs::solo_btn(2);
    a.mouse_down(z.x + s.x + 4.0, z.y + s.y + 4.0);
    a.mouse_up();
    assert!(a.studio.rack.channels[2].solo && !a.studio.rack.audible(ch));
    // volume knob: drag up lowers... raises, double click resets
    let k = bs::volume_knob(1);
    let (kx, ky) = (z.x + k.x + 11.0, z.y + k.y + 11.0);
    a.mouse_down(kx, ky);
    a.mouse_drag(kx, ky + 60.0);
    a.mouse_up();
    assert!(
        a.studio.rack.channels[1].volume < 0.9,
        "{}",
        a.studio.rack.channels[1].volume
    );
    a.tick(1.0);
    a.mouse_down(kx, ky);
    a.mouse_up();
    a.tick(0.1);
    a.mouse_down(kx, ky);
    a.mouse_up();
    assert!((a.studio.rack.channels[1].volume - 1.0).abs() < 1e-6);
}

#[test]
fn beat_station_patterns_and_channels() {
    use yamaar_ui::beatstation as bs;
    let (mut a, z) = rack_app();
    let click = |a: &mut StudioApp, r: yamaar_gfx::Rect| {
        a.mouse_down(z.x + r.x + r.w * 0.5, z.y + r.y + r.h * 0.5);
        a.mouse_up();
    };
    click(&mut a, bs::ADD_PATTERN_BTN);
    assert_eq!(a.studio.rack.patterns.len(), 2);
    assert_eq!(a.studio.rack.pattern().unwrap().name, "Pattern 2");
    click(&mut a, bs::DUP_PATTERN_BTN);
    assert_eq!(a.studio.rack.patterns.len(), 3);
    click(&mut a, bs::DELETE_PATTERN_BTN);
    assert_eq!(a.studio.rack.patterns.len(), 2);
    // chip selection
    let names: Vec<String> = a
        .studio
        .rack
        .patterns
        .iter()
        .map(|p| p.name.clone())
        .collect();
    let r = bs::chip_rects(&names)[0];
    click(&mut a, r);
    assert_eq!(a.studio.rack.pattern().unwrap().name, "Pattern 1");
    // 32 steps
    click(&mut a, bs::step_buttons()[1].1);
    assert_eq!(a.studio.rack.pattern().unwrap().steps, 32);
    assert!(a.undo());
    assert_eq!(a.studio.rack.pattern().unwrap().steps, 16);
    // add channel through the menu: first item is the Kick
    let n = a.studio.rack.channels.len();
    click(&mut a, bs::add_channel_btn(n));
    a.mouse_down(
        z.x + bs::add_channel_btn(n).x + 20.0,
        z.y + bs::add_channel_btn(n).y + 14.0 + 10.0,
    );
    a.mouse_up();
    assert_eq!(a.studio.rack.channels.len(), n + 1);
    // right click a row: delete
    a.context_click(z.x + 20.0, z.y + bs::row_y(n) + 10.0);
    a.mouse_down(z.x + 30.0, z.y + bs::row_y(n) + 10.0 + 18.0);
    a.mouse_up();
    assert_eq!(a.studio.rack.channels.len(), n);
}

#[test]
fn beat_station_long_patterns_scroll_sideways() {
    let (mut a, z) = rack_app();
    a.studio.rack.set_pattern_steps(64);
    assert!(a.wheel(z.x + 600.0, z.y + 60.0, 0.0, 3.0));
    assert!(a.studio.rack_scroll > 0);
    let (x, y) = cell(z, 0, 3);
    let id = a.studio.rack.channels[0].id;
    let k = a.studio.rack_scroll + 3;
    a.mouse_down(x, y);
    a.mouse_up();
    assert_eq!(
        a.studio.rack.step(id, k).0,
        !yamaar_ui::studio::demo_rack().step(id, k).0 || true
    );
    assert!(a.studio.rack.step(id, k).0);
}

/// Campaign 11: with more channels than the band shows, the rows scroll and every row stays reachable.
#[test]
fn beat_station_rows_scroll_vertically_and_stay_reachable() {
    use yamaar_ui::beatstation as bs;
    let (mut a, z) = rack_app();
    while a.studio.rack.add_channel("kick").is_some() {}
    let n = a.studio.rack.channels.len();
    assert_eq!(n, yamaar_ui::rack::MAX_CHANNELS, "filled to the cap");
    let max = bs::max_scroll_y(n, z.h);
    assert!(max > 0.0, "{n} rows overflow a zone {} px high", z.h);
    assert_eq!(a.studio.rack_scroll_y, 0.0);
    // the wheel over the rows scrolls them down, one row per notch, and stops at the end
    assert!(a.wheel(z.x + 150.0, z.y + 100.0, 0.0, 3.0));
    assert_eq!(a.studio.rack_scroll_y, bs::ROW_H);
    for _ in 0..200 {
        a.wheel(z.x + 150.0, z.y + 100.0, 0.0, 3.0);
    }
    assert_eq!(a.studio.rack_scroll_y, max, "clamped to the last row");
    assert!(!a.wheel(z.x + 150.0, z.y + 100.0, 0.0, 3.0));
    // the last row is now on screen: clicking its step toggles it, and its name area selects it
    let last = n - 1;
    let on_screen = z.y + bs::row_y(last) - max;
    assert!(
        on_screen + bs::ROW_H <= z.y + z.h - bs::LANE_H + 0.5,
        "last row inside the band"
    );
    let id = a.studio.rack.channels[last].id;
    let before = a.studio.rack.step(id, 2).0;
    a.mouse_down(
        z.x + bs::CONTROLS_W + 2.0 * bs::CELL_W + 10.0,
        on_screen + 14.0,
    );
    a.mouse_up();
    assert_ne!(
        a.studio.rack.step(id, 2).0,
        before,
        "the last row's step was toggled"
    );
    a.mouse_down(z.x + 20.0, on_screen + 14.0);
    a.mouse_up();
    assert_eq!(a.studio.rack.selected_channel, id);
    // scrolling back to the top restores row 0
    for _ in 0..200 {
        a.wheel(z.x + 150.0, z.y + 100.0, 0.0, -3.0);
    }
    assert_eq!(a.studio.rack_scroll_y, 0.0);
    let first = a.studio.rack.channels[0].id;
    a.mouse_down(z.x + 20.0, z.y + bs::row_y(0) + 14.0);
    a.mouse_up();
    assert_eq!(a.studio.rack.selected_channel, first);
}

/// Campaign 11: a new channel past the visible rows is scrolled into view; shrinking the rack clamps the scroll.
#[test]
fn beat_station_new_channel_is_revealed_and_scroll_is_clamped() {
    use yamaar_ui::beatstation as bs;
    let (mut a, z) = rack_app();
    while a.studio.rack.channels.len() < yamaar_ui::rack::MAX_CHANNELS - 1 {
        a.studio.rack.add_channel("kick");
    }
    let n = a.studio.rack.channels.len();
    let c = bs::add_channel_btn(n);
    a.mouse_down(
        z.x + c.x + 4.0,
        z.y + c.y + 4.0 - bs::max_scroll_y(n, z.h).min(0.0),
    );
    a.mouse_up();
    // the button is below the band until scrolled: scroll, then use it
    for _ in 0..200 {
        a.wheel(z.x + 150.0, z.y + 100.0, 0.0, 3.0);
    }
    let sy = a.studio.rack_scroll_y;
    let btn = bs::add_channel_btn(n);
    a.mouse_down(z.x + btn.x + 4.0, z.y + btn.y + 4.0 - sy);
    a.mouse_up();
    a.mouse_down(z.x + btn.x + 24.0, z.y + btn.y + 4.0 - sy + 24.0);
    a.mouse_up();
    assert_eq!(a.studio.rack.channels.len(), n + 1);
    let i = a.studio.rack.channel_row().unwrap();
    assert_eq!(i, n, "the new channel is selected");
    let row_top = bs::row_y(i) - a.studio.rack_scroll_y;
    assert!(
        row_top >= bs::PICKER_H - 0.5 && row_top + bs::ROW_H <= z.h - bs::LANE_H + 0.5,
        "the new row is inside the band: {row_top}"
    );
    // a stale offset from a longer rack is clamped, not trusted
    a.studio.rack_scroll_y = 1.0e6;
    assert!(a.rack_scroll_y_for_test(z.h) <= bs::max_scroll_y(a.studio.rack.channels.len(), z.h));
}

/// Campaign 11: more pattern chips than the strip holds scroll; the selected pattern's chip is kept visible.
#[test]
fn beat_station_pattern_chips_overflow_scrolls_and_follows_selection() {
    use yamaar_ui::beatstation as bs;
    let (mut a, z) = rack_app();
    while a.studio.rack.patterns.len() < yamaar_ui::rack::MAX_PATTERNS {
        a.studio.rack.add_pattern();
    }
    let np = a.studio.rack.patterns.len();
    assert_eq!(np, yamaar_ui::rack::MAX_PATTERNS);
    let names = |a: &StudioApp| -> Vec<String> {
        a.studio
            .rack
            .patterns
            .iter()
            .map(|p| p.name.clone())
            .collect()
    };
    let right = bs::CHIP_AREA.x + bs::CHIP_AREA.w;
    assert!(
        bs::chip_rects(&names(&a)).last().unwrap().x > right,
        "the last chip is outside the strip"
    );
    // wheel over the strip scrolls the chips
    assert!(a.wheel(z.x + 300.0, z.y + 15.0, 0.0, 3.0));
    assert_eq!(a.studio.rack_chip_scroll, 1);
    // select the last pattern with the Next arrow until it wraps / reaches the end: its chip must be inside the strip
    a.studio.rack.selected_pattern = a.studio.rack.patterns[np - 2].id;
    a.mouse_down(
        z.x + bs::NEXT_PATTERN_BTN.x + 4.0,
        z.y + bs::NEXT_PATTERN_BTN.y + 4.0,
    );
    a.mouse_up();
    let sel = a.studio.rack.pattern_index().unwrap();
    assert_eq!(sel, np - 1);
    let r = bs::chip_rects_from(&names(&a), a.studio.rack_chip_scroll)[sel];
    assert!(
        r.x >= bs::CHIP_AREA.x && r.x + r.w <= right,
        "selected chip {r:?} inside the strip"
    );
    // clicking a chip that is visible selects exactly that pattern
    let first_vis = a.studio.rack_chip_scroll;
    let r0 = bs::chip_rects_from(&names(&a), first_vis)[first_vis + 1];
    a.mouse_down(z.x + r0.x + 5.0, z.y + r0.y + 5.0);
    a.mouse_up();
    assert_eq!(a.studio.rack.pattern_index(), Some(first_vis + 1));
}

#[test]
fn tune_editor_modes_chips_keys_knobs_and_undo() {
    use yamaar_fxparams::tune as t;
    use yamaar_ui::tuneeditor::{key_rect, tune_layout};
    let (mut a, sel, zone) = plugins_app(&["tune"]);
    let lay = tune_layout(yamaar_ui::plugins::editor_rect(zone.w, zone.h));
    let at = |r: yamaar_gfx::Rect| (zone.x + r.x + r.w * 0.5, zone.y + r.y + r.h * 0.5);
    let p = |a: &StudioApp| a.studio.tracks[sel].lane.params_of(0);
    assert_eq!(p(&a).len(), t::COUNT);
    // mode pill: Hard Tune sets speed 0, humanize 0
    let (x, y) = at(lay.modes[2]);
    a.mouse_down(x, y);
    a.mouse_up();
    assert_eq!(t::param_value(t::MODE, p(&a)[t::MODE]) as usize, 2);
    assert_eq!(t::param_value(t::SPEED, p(&a)[t::SPEED]), 0.0);
    // speed chip Medium = 60 ms
    let (x, y) = at(lay.chips[2]);
    a.mouse_down(x, y);
    a.mouse_up();
    assert!((t::param_value(t::SPEED, p(&a)[t::SPEED]) - 60.0).abs() < 0.5);
    assert!(a.undo());
    assert_eq!(t::param_value(t::SPEED, p(&a)[t::SPEED]), 0.0);
    // Low Latency and Preserve toggle
    let (x, y) = at(lay.low_latency);
    a.mouse_down(x, y);
    a.mouse_up();
    assert!(p(&a)[t::LOW_LATENCY] >= 0.5);
    let (x, y) = at(lay.preserve);
    let was = p(&a)[t::FORMANT_PRESERVE];
    a.mouse_down(x, y);
    a.mouse_up();
    assert_ne!(p(&a)[t::FORMANT_PRESERVE], was);
    // a keyboard key switches a note off, again on
    let k = key_rect(lay.keyboard, 0);
    let (x, y) = at(yamaar_gfx::Rect::new(k.x, k.y + k.h * 0.8, k.w, 2.0));
    a.mouse_down(x, y);
    a.mouse_up();
    assert_eq!(
        t::param_value(t::NOTE_BYPASS, p(&a)[t::NOTE_BYPASS]) as u32 & 1,
        1
    );
    a.mouse_down(x, y);
    a.mouse_up();
    assert_eq!(
        t::param_value(t::NOTE_BYPASS, p(&a)[t::NOTE_BYPASS]) as u32 & 1,
        0
    );
    // Mix knob drags and double click resets
    let (x, y) = at(lay.knobs[4]);
    let before = p(&a)[t::MIX];
    a.mouse_down(x, y);
    a.mouse_drag(x, y + 55.0);
    a.mouse_up();
    assert!(p(&a)[t::MIX] < before);
    a.tick(1.0);
    a.mouse_down(x, y);
    a.mouse_up();
    a.tick(0.1);
    a.mouse_down(x, y);
    a.mouse_up();
    assert!((p(&a)[t::MIX] - before).abs() < 1e-6);
    // Reset keeps key, scale and gains
    let (x, y) = at(lay.reset);
    a.mouse_down(x, y);
    a.mouse_up();
    assert_eq!(p(&a)[t::LOW_LATENCY], t::param_default(t::LOW_LATENCY));
}

#[test]
fn beat_station_place_adds_a_pattern_clip_and_undo_removes_it() {
    let (mut a, z) = rack_app();
    // the demo has no pattern track: Place makes one (and the clip) in one undo step
    assert!(!a.studio.tracks.iter().any(|t| t.lane.is_pattern));
    let tracks = a.studio.tracks.len();
    let pid = a.studio.rack.selected_pattern;
    let n = a.studio.clips.len();
    let r = yamaar_ui::beatstation::PLACE_BTN;
    a.mouse_down(z.x + r.x + 5.0, z.y + r.y + 5.0);
    a.mouse_up();
    assert_eq!(a.studio.clips.len(), n + 1);
    let c = a.studio.clips.last().unwrap();
    assert_eq!(c.pattern, pid);
    assert!(a.studio.tracks[c.row].lane.is_pattern, "on a pattern track");
    assert_eq!(a.studio.tracks.len(), tracks + 1);
    assert!(a.undo());
    assert_eq!(a.studio.clips.len(), n);
    assert_eq!(a.studio.tracks.len(), tracks, "the track went with it");
}

#[test]
fn compressor_sidechain_button_picks_a_source_and_undo_clears_it() {
    use yamaar_ui::fxeditor::editor_layout;
    use yamaar_ui::plugins::editor_rect;
    let (mut a, sel, zone) = plugins_app(&["compressor"]);
    let lay = editor_layout(editor_rect(zone.w, zone.h), "compressor", 1);
    let r = lay.sync_button;
    assert!(r.w > 20.0, "the compressor has a sidechain button");
    let other = a
        .studio
        .tracks
        .iter()
        .enumerate()
        .position(|(i, t)| {
            i != sel
                && matches!(
                    t.kind,
                    yamaar_ui::arrangement::RowKind::Audio | yamaar_ui::arrangement::RowKind::Midi
                )
        })
        .unwrap();
    for (i, t) in a.studio.tracks.iter_mut().enumerate() {
        t.id = i as i64 + 1; // the demo rows carry no ids
    }
    let (oid, oname) = (
        a.studio.tracks[other].id,
        a.studio.tracks[other].header.name.clone(),
    );
    a.mouse_down(zone.x + r.x + r.w * 0.5, zone.y + r.y + r.h * 0.5);
    a.mouse_up();
    let e = a
        .menu_entries()
        .into_iter()
        .find(|e| e.0.starts_with(&oname))
        .expect("source listed");
    a.mouse_down(e.2.x + 10.0, e.2.y + 5.0);
    assert_eq!(a.studio.tracks[sel].lane.sc_of(0), (oid, true));
    assert!(a.undo());
    assert_eq!(a.studio.tracks[sel].lane.sc_of(0).0, -1);
}

#[test]
fn beat_station_play_button_toggles_the_transport() {
    use yamaar_ui::app::TransportRequest;
    let (mut a, z) = rack_app();
    let r = yamaar_ui::beatstation::PLAY_BTN;
    a.mouse_down(z.x + r.x + 5.0, z.y + r.y + 5.0);
    a.mouse_up();
    assert!(a.studio.header.playing);
    assert_eq!(a.requests.last(), Some(&TransportRequest::Play));
    a.mouse_down(z.x + r.x + 5.0, z.y + r.y + 5.0);
    a.mouse_up();
    assert!(!a.studio.header.playing);
    assert_eq!(a.requests.last(), Some(&TransportRequest::Pause));
}

#[test]
fn master_meter_follows_the_output_peaks_and_falls_back() {
    let mut a = StudioApp::new();
    assert!(a.set_output_peaks(0.5, 0.1, 0.016));
    let (strips, master) = yamaar_ui::studio::mixer_strips(&a.studio);
    let _ = strips;
    // 0.5 = -6 dB = 0.9 on the 60 dB scale; 0.1 = -20 dB
    assert!(
        (master.level.0 - 0.9).abs() < 0.01 && (master.level.1 - 2.0 / 3.0).abs() < 0.01,
        "{:?}",
        master.level
    );
    assert!(master.hold.0 >= master.level.0 && !master.clip);
    // the level falls at 24 dB/s, the hold slower
    a.set_output_peaks(0.0, 0.0, 1.0);
    assert!(a.studio.meter.0 < 0.55 && a.studio.meter_hold.0 > a.studio.meter.0);
    // a full-scale peak lights the clip lamp
    a.set_output_peaks(1.0, 0.2, 0.016);
    assert!(yamaar_ui::studio::mixer_strips(&a.studio).1.clip);
}

#[test]
fn deleting_a_sidechain_source_track_removes_the_sidechain_and_undo_restores_it() {
    let mut a = StudioApp::new();
    for (i, t) in a.studio.tracks.iter_mut().enumerate() {
        t.id = i as i64 + 1; // the demo rows carry no ids
    }
    let src = 1usize; // a track that can be deleted (not the Master)
    let user = a
        .studio
        .tracks
        .iter()
        .position(|t| {
            t.kind == yamaar_ui::arrangement::RowKind::Audio && t.id != a.studio.tracks[src].id
        })
        .unwrap();
    let (src_id, user_id) = (a.studio.tracks[src].id, a.studio.tracks[user].id);
    {
        let l = &mut a.studio.tracks[user].lane;
        l.inserts = vec!["compressor".into(), "compressor".into()];
        l.insert_sc = vec![(src_id, true), (src_id, false)];
    }
    let n = a.studio.tracks.len();
    let (x, y) = header_xy(&a, src);
    assert!(a.context_click(x, y));
    choose(&mut a, "Delete track");
    assert_eq!(a.studio.tracks.len(), n - 1);
    let user_row = a
        .studio
        .tracks
        .iter()
        .position(|t| t.id == user_id)
        .unwrap();
    let l = &a.studio.tracks[user_row].lane;
    assert_eq!(
        (l.sc_of(0), l.sc_of(1)),
        ((-1, true), (-1, true)),
        "sidechains to the deleted track are removed"
    );
    assert!(
        a.studio
            .status_message
            .contains("2 compressor sidechain(s)"),
        "{}",
        a.studio.status_message
    );
    // other sidechains are untouched and Undo brings the removed ones back with the track
    assert!(a.undo());
    assert_eq!(a.studio.tracks.len(), n);
    let user_row = a
        .studio
        .tracks
        .iter()
        .position(|t| t.id == user_id)
        .unwrap();
    let l = &a.studio.tracks[user_row].lane;
    assert_eq!((l.sc_of(0), l.sc_of(1)), ((src_id, true), (src_id, false)));
}

#[test]
fn track_meters_follow_engine_peaks_by_id_and_fall_back() {
    let mut a = StudioApp::new();
    for (i, t) in a.studio.tracks.iter_mut().enumerate() {
        t.id = i as i64 + 1;
    }
    assert!(a.set_track_peaks(&[(1, 0.5, 0.1)], 0.016));
    let (strips, _) = yamaar_ui::studio::mixer_strips(&a.studio);
    assert!(
        (strips[0].level.0 - 0.9).abs() < 0.01,
        "{:?}",
        strips[0].level
    );
    assert_eq!(strips[1].level, (0.0, 0.0), "other tracks stay silent");
    // not reported any more → decays
    a.set_track_peaks(&[], 1.0);
    let (strips, _) = yamaar_ui::studio::mixer_strips(&a.studio);
    assert!(strips[0].level.0 < 0.55 && strips[0].hold.0 > strips[0].level.0);
    // a full-scale peak lights that strip's clip lamp
    a.set_track_peaks(&[(1, 1.0, 0.0)], 0.016);
    assert!(yamaar_ui::studio::mixer_strips(&a.studio).0[0].clip);
}

#[test]
fn header_master_meter_follows_the_output_holds_the_peak_and_clears_on_click() {
    let mut a = StudioApp::new();
    assert!(a.set_output_peaks(0.5, 0.25, 0.016));
    assert!((a.studio.header.meter_left.0 - 0.5).abs() < 1e-6);
    a.set_output_peaks(0.0, 0.0, 1.0); // 24 dB later the level has fallen, the hold has not
    let h = &a.studio.header;
    assert!(h.meter_left.0 < 0.05 && (h.meter_left.1 - 0.5).abs() < 1e-6);
    a.set_output_peaks(1.2, 0.0, 0.016);
    assert!(a.studio.header.clipping);
    let r = yamaar_ui::header::header_right(yamaar_ui::studio::vw())
        .meter
        .expect("meter shown at the reference width");
    a.mouse_down(r.x + 5.0, r.y + 5.0);
    a.mouse_up();
    let h = &a.studio.header;
    assert!(!h.clipping && h.meter_left.1 == 0.0 && h.meter_right.1 == 0.0);
}

#[test]
fn effect_meters_follow_engine_peaks_by_track_and_insert_and_fall_back() {
    let mut a = StudioApp::new();
    for (i, t) in a.studio.tracks.iter_mut().enumerate() {
        t.id = i as i64 + 1;
        t.lane.inserts = vec!["compressor".into()];
    }
    assert!(a.set_fx_peaks(&[(2, 0, 0.5, 0.25, 6.0)], 0.016));
    let m = a.studio.fx_meters[&(2, 0)];
    assert!(
        (m.input - 0.9).abs() < 0.01 && m.output < m.input && (m.gain_reduction - 6.0).abs() < 0.01
    );
    assert!(
        a.studio.fx_meters[&(1, 0)] == Default::default(),
        "other effects stay silent"
    );
    // not reported any more → everything decays
    a.set_fx_peaks(&[], 1.0);
    let m = a.studio.fx_meters[&(2, 0)];
    assert!(m.input < 0.55 && m.gain_reduction < 0.001);
}

#[test]
fn home_key_returns_to_start_like_the_button() {
    use yamaar_ui::app::{AppKey, TransportRequest};
    let mut a = StudioApp::new();
    a.studio.view.playhead_beats = 12.0;
    a.requests.clear();
    assert!(a.key(AppKey::Home));
    assert_eq!(a.studio.view.playhead_beats, 0.0);
    assert_eq!(a.requests, vec![TransportRequest::Seek(0.0)]);
    // the |< button does the same
    a.studio.view.playhead_beats = 7.0;
    a.requests.clear();
    a.mouse_down(380.0, 25.0);
    a.mouse_up();
    assert_eq!(a.studio.view.playhead_beats, 0.0);
    assert_eq!(a.requests, vec![TransportRequest::Seek(0.0)]);
}
