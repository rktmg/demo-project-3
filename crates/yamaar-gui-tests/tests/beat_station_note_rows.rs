//! #17: a Beat Station channel that plays notes in the pattern shows them as a preview row; the view state carries the notes
//! and a click on such a row does not toggle steps. AUTOMATED headless test of the state mapping.

use yamaar_ui::arrangement::MidiNote;
use yamaar_ui::studio::{beat_station_view, demo_state};

#[test]
fn a_channel_with_notes_carries_them_into_the_view() {
    let mut st = demo_state();
    st.rack = yamaar_ui::studio::demo_rack();
    let ch = st.rack.channels[0].id;
    let pid = st.rack.selected_pattern;
    let pat = st.rack.patterns.iter_mut().find(|p| p.id == pid).unwrap();
    pat.notes_mut(ch).push(MidiNote {
        pitch: 64,
        start: 0.5,
        length: 1.0,
        velocity: 0.8,
    });
    let v = beat_station_view(&st);
    assert_eq!(v.channels[0].notes, vec![(0.5, 1.0, 64, 0.8)]);
    assert!(
        v.channels[1].notes.is_empty(),
        "the other rows keep their steps"
    );
}
