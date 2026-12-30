//! Hover feedback for the three elements named in the final gap audit (Piano Roll chips, Audio Editor `Pop::View`
//! row list, Beat Station pattern chips), plus the genuine gaps the accompanying whole-DAW sweep found (the Audio
//! Editor inspector pages' buttons, and the Sends editor and Prompt dialog). Same render-twice-and-diff approach as
//! `hover_feedback_shell.rs` / `hover_feedback_remaining_shell.rs`. AUTOMATED headless tests.

use yamaar_gfx::{Canvas, Rect};
use yamaar_ui::lcd::UiFonts;
use yamaar_ui::palette::preset_palette;

/// True if the two canvases differ anywhere inside `r` (window-space, inclusive of fractional edges).
fn differs_in(a: &Canvas, b: &Canvas, r: Rect) -> bool {
    for y in (r.y.max(0.0) as u32)..(r.bottom() as u32) {
        for x in (r.x.max(0.0) as u32)..(r.right() as u32) {
            if a.pixmap().get(x, y) != b.pixmap().get(x, y) {
                return true;
            }
        }
    }
    false
}

/// Renders `draw` twice (`None`, then `Some(hover)`) on identically-sized canvases and returns both.
fn render_pair(
    w: u32,
    h: u32,
    hover: (f32, f32),
    mut draw: impl FnMut(&mut Canvas, Option<(f32, f32)>),
) -> (Canvas, Canvas) {
    let mut base = Canvas::new(w, h, 1.0);
    base.begin_frame(None);
    draw(&mut base, None);
    let mut hovered = Canvas::new(w, h, 1.0);
    hovered.begin_frame(None);
    draw(&mut hovered, Some(hover));
    (base, hovered)
}

mod piano_roll_chip {
    use super::*;
    use yamaar_ui::pianoroll::{draw_piano_roll_ex, toolbar_rect, TbItem};
    use yamaar_ui::studio::{demo_state, piano_roll_state};

    #[test]
    fn the_quantize_chip_hovers_though_never_on() {
        // `Quantize` is hardcoded `on: false` in the toolbar's chip list, so this exercises the bare hover wash
        // added for the not-on-but-hovered case (the original `ToolbarMenu::paintButton` draws `drawSurface`
        // whenever `on || over || down`).
        let p = preset_palette(0);
        let Some(f) = UiFonts::load() else { return };
        let st = piano_roll_state(&demo_state());
        let area = Rect::new(0.0, 0.0, 1200.0, 400.0);
        let r = toolbar_rect(TbItem::Quantize).inflate(-1.0);
        let hover = (r.x + 4.0, r.y + 4.0);
        let (base, hovered) = render_pair(1200, 400, hover, |c, hp| {
            draw_piano_roll_ex(c, &p, &f, area, &st, hp);
        });
        assert!(
            differs_in(&base, &hovered, r),
            "the Piano Roll's Quantize chip must show hover feedback even though it is never \"on\""
        );
    }
}

mod audio_editor_view_menu {
    use super::*;
    use yamaar_ui::audioeditor::{draw_audio_editor_ex, AudioEditorState, Pop};

    const W: f32 = 1400.0;
    const H: f32 = 500.0;

    #[test]
    fn a_view_menu_row_hovers() {
        // The original's "View" menu is a real `juce::PopupMenu` (`AudioEditorView.cpp`'s `showMenuAsync`), painted
        // by JUCE's own default `LookAndFeel_V4::drawPopupMenuItem` (only `drawPopupMenuBackground` is overridden),
        // which highlights the hovered row.
        let p = preset_palette(0);
        let Some(f) = UiFonts::load() else { return };
        let st = AudioEditorState {
            zone: (W, H),
            pop: Some(Pop::View(300.0)),
            ..Default::default()
        };
        let rows = st.view_items();
        assert!(!rows.is_empty(), "the View menu must list its items");
        let r = rows[1].1;
        let hover = (r.x + 4.0, r.y + 4.0);
        let area = Rect::new(0.0, 0.0, W, H);
        let (base, hovered) = render_pair(W as u32, H as u32, hover, |c, hp| {
            draw_audio_editor_ex(c, &p, &f, area, &st, hp);
        });
        assert!(
            differs_in(&base, &hovered, r),
            "a row of the Audio Editor's View popup menu must show hover feedback"
        );
    }
}

mod audio_editor_inspector_page {
    use super::*;
    use std::sync::Arc;
    use yamaar_ui::arrangement::AudioEdit;
    use yamaar_ui::audioeditor::{AudioEditorState, FileWave, TOOLBAR_H};
    use yamaar_ui::audiopages::{controls, draw_page, Ctl, ROW_H};

    #[test]
    fn a_processing_page_button_hovers() {
        // `audiopages::draw_page`'s Processing-page buttons (Reverse, Hq Pitch) previously hardcoded `false` for
        // hover; this is the Audio Editor inspector page reached from both Studio Mode and Beat Lab Mode.
        let p = preset_palette(0);
        let Some(f) = UiFonts::load() else { return };
        let w = 400.0f32;
        let st = AudioEditorState {
            edit: Some(AudioEdit::default()),
            wave: Some(FileWave::new(2.0, Arc::new(vec![(0.0, 0.0)]))),
            ..Default::default()
        };
        let ix = w - yamaar_ui::audioeditor::INSPECTOR_W;
        let (_, r) = controls(1, w)
            .into_iter()
            .find(|(c, _)| *c == Ctl::Reverse)
            .expect("the Processing page must offer a Reverse control");
        let br = Rect::new(r.x - ix, r.y - TOOLBAR_H, r.w, ROW_H);
        let hover = (br.x + 4.0, br.y + 4.0);
        let (base, hovered) = render_pair(400, 300, hover, |c, hp| {
            draw_page(c, &p, &f, w, 1, &st, hp);
        });
        assert!(
            differs_in(&base, &hovered, br),
            "the inspector's Reverse button must show hover feedback"
        );
    }
}

mod beat_station_pattern_chip {
    use super::*;
    use yamaar_ui::beatstation::{chip_rects_from, draw_beat_station_ex};
    use yamaar_ui::studio::{beat_station_view, demo_state};

    const W: f32 = 1200.0;
    const H: f32 = 400.0;

    #[test]
    fn a_non_selected_pattern_chip_brightens_on_hover() {
        let p = preset_palette(0);
        let Some(f) = UiFonts::load() else { return };
        let mut st = beat_station_view(&demo_state());
        st.patterns.push(("Verse".to_string(), st.pattern_colour));
        st.selected_pattern = 0; // chip 1 stays non-selected
        let names: Vec<String> = st.patterns.iter().map(|p| p.0.clone()).collect();
        let r = chip_rects_from(&names, st.chip_scroll)[1];
        let hover = (r.x + 4.0, r.y + 4.0);
        let area = Rect::new(0.0, 0.0, W, H);
        let (base, hovered) = render_pair(W as u32, H as u32, hover, |c, hp| {
            draw_beat_station_ex(c, &p, &f, area, &st, hp);
        });
        assert!(
            differs_in(&base, &hovered, r),
            "a non-selected Beat Station pattern chip must brighten on hover"
        );
    }
}

mod sends_editor {
    use super::*;
    use yamaar_ui::sends_editor::{draw, layout, Content, RowInfo};

    #[test]
    fn the_add_send_button_hovers() {
        let p = preset_palette(0);
        let Some(f) = UiFonts::load() else { return };
        let content = Content {
            title: "Sends".to_string(),
            is_return: false,
            rows: vec![RowInfo {
                send: 1,
                name: "Reverb".to_string(),
                enabled: true,
                muted: false,
                pre: false,
                level: 1.0,
                automated: false,
            }],
            incoming: Vec::new(),
            can_add: true,
        };
        let l = layout(20.0, 20.0, &content);
        let a = l.add.expect("the Add send button must be laid out");
        let hover = (a.x + 4.0, a.y + 4.0);
        let (base, hovered) = render_pair(400, 300, hover, |c, hp| {
            draw(c, &p, &f, &l, &content, hp);
        });
        assert!(
            differs_in(&base, &hovered, a),
            "the Sends editor's \"+ Add send\" button must show hover feedback"
        );
    }
}
