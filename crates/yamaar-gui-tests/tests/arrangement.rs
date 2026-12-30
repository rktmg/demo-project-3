#[path = "support/approved.rs"]
mod approved;

use yamaar_gfx::{Canvas, Color, Rect};
use yamaar_ui::arrangement::*;
use yamaar_ui::lcd::UiFonts;
use yamaar_ui::palette::preset_palette;

#[test]
fn wave_envelope_is_bounded_and_deterministic() {
    for seed in [0, 3, 701, 999] {
        for i in 0..400 {
            let a = wave_amp(seed, i as f64 * 0.37);
            assert!((0.05..=1.0).contains(&a));
            assert_eq!(a, wave_amp(seed, i as f64 * 0.37));
        }
    }
}

#[test]
fn arrangement_matches_its_approved_look() {
    let Some(f) = UiFonts::load() else { return };
    let orange = Color::argb(0xffff8a2b);
    let row = |y: f32, kind, parent| ArrRow {
        y,
        base_h: 72.0,
        height: 72.0,
        kind,
        colour: orange,
        parent,
    };
    let rows = vec![
        row(0.0, RowKind::Folder, None),
        row(72.0, RowKind::Audio, Some(0)),
        row(144.0, RowKind::Audio, Some(0)),
    ];
    let clip = |row, start, length, name: &str, seed| ArrClip {
        id: 0,
        origin: 0,
        trim_beats: 0.0,
        row,
        start,
        length,
        name: name.into(),
        wave_seed: seed,
        selected: false,
        notes: vec![],
        source: None,
        pattern: 0,
        controls: Vec::new(),
        audio_edit: None,
    };
    // the seeds were fitted to the capture (the original draws random ones per clip)
    let clips = vec![
        clip(1, 0.0, 16.0, "Kick Loop", 3),
        clip(2, 4.0, 12.0, "Hats & Snare", 701),
        clip(1, 16.0, 16.0, "Kick Loop", 920),
        clip(2, 20.0, 12.0, "Hats & Snare", 530),
        clip(1, 32.0, 16.0, "Kick Loop", 412),
    ];
    let mut c = Canvas::new(900, 216, 1.0);
    c.begin_frame(None);
    draw_arrangement(
        &mut c,
        &preset_palette(0),
        &f,
        Rect::new(0.0, 0.0, 900.0, 216.0),
        &rows,
        &clips,
        &yamaar_ui::rack::RackState::default(),
        &ArrView::default(),
    );
    approved::check("arrangement", &c, (0, 0, 900, 216));
}

/// A pattern clip shows the pattern's own colour and its steps (repeated to the clip's end), not a waveform.
#[test]
fn a_pattern_clip_draws_its_steps_in_the_pattern_colour() {
    use yamaar_ui::rack::{RackChannel, RackPattern, RackRow, RackState};
    let Some(f) = UiFonts::load() else { return };
    let rows = vec![ArrRow {
        y: 0.0,
        base_h: 72.0,
        height: 72.0,
        kind: RowKind::Audio,
        colour: Color::argb(0xffff8a2b),
        parent: None,
    }];
    let clips = vec![ArrClip {
        id: 1,
        origin: 0,
        trim_beats: 0.0,
        row: 0,
        start: 0.0,
        length: 8.0,
        name: "Pattern 1".into(),
        wave_seed: 1,
        selected: false,
        notes: vec![],
        source: None,
        pattern: 7,
        controls: Vec::new(),
        audio_edit: None,
    }];
    let rack = RackState {
        channels: vec![RackChannel {
            id: 1,
            name: "Kick".into(),
            source: "kick".into(),
            colour: 0xffff0000,
            volume: 1.0,
            pan: 0.0,
            mute: false,
            solo: false,
            route_track: -1,
            insert: 0,
        }],
        patterns: vec![RackPattern {
            id: 7,
            name: "Beat A".into(),
            steps: 16,
            colour: 0xff00ff00,
            rows: vec![RackRow {
                channel: 1,
                steps: vec![(0, 100, true), (8, 100, true)],
            }],
            note_sets: Vec::new(),
        }],
        ..RackState::default()
    };
    let draw = |rack: &RackState| {
        let mut c = Canvas::new(900, 216, 1.0);
        c.begin_frame(None);
        draw_arrangement(
            &mut c,
            &preset_palette(0),
            &f,
            Rect::new(0.0, 0.0, 900.0, 216.0),
            &rows,
            &clips,
            rack,
            &ArrView::default(),
        );
        c
    };
    let c = draw(&rack);
    let r = yamaar_ui::arrangement::clip_rect(&ArrView::default(), &rows[clips[0].row], &clips[0]);
    let rgb = |x: f32, y: f32| {
        let v = c.pixmap().get(x as u32, y as u32);
        ((v >> 16) & 255, (v >> 8) & 255, v & 255)
    };
    // the header carries the pattern colour (green-dominant)
    let head = rgb(r.x + r.w - 10.0, r.y + 5.0);
    assert!(head.1 > head.0 && head.1 > head.2, "{head:?}");
    // the first step starts at the clip's left edge, row 0: a light red bar
    let step = rgb(r.x + 2.0, r.y + 14.0 + 3.0);
    assert!(step.0 > 200 && step.1 < 200, "{step:?}");
    // an unknown pattern id is reported in the label and draws no steps (differs from the known one)
    let missing = draw(&RackState::default());
    assert_ne!(c.pixmap().pixels(), missing.pixmap().pixels());
}
