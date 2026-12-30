use yamaar_gfx::{png, Canvas, Color, Rect};
use yamaar_ui::arrangement::*;
use yamaar_ui::lcd::UiFonts;
use yamaar_ui::palette::preset_palette;

pub fn demo_rows_clips() -> (Vec<ArrRow>, Vec<ArrClip>) {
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
    let clips = vec![
        clip(1, 0.0, 16.0, "Kick Loop", 3),
        clip(2, 4.0, 12.0, "Hats & Snare", 701),
        clip(1, 16.0, 16.0, "Kick Loop", 920),
        clip(2, 20.0, 12.0, "Hats & Snare", 530),
        clip(1, 32.0, 16.0, "Kick Loop", 412),
    ];
    (rows, clips)
}
fn main() {
    let out = std::env::args().nth(1).expect("png");
    let f = UiFonts::load().expect("fonts");
    let (rows, clips) = demo_rows_clips();
    let mut c = Canvas::new(920, 216, 1.0);
    c.begin_frame(None);
    draw_arrangement(
        &mut c,
        &preset_palette(0),
        &f,
        Rect::new(0.0, 0.0, 920.0, 216.0),
        &rows,
        &clips,
        &yamaar_ui::rack::RackState::default(),
        &ArrView::default(),
    );
    std::fs::write(out, png::encode_pixmap(c.pixmap())).unwrap();
}
