use super::*;

fn note(s: i64, e: i64, p: i32, v: f32) -> PlaybackNote {
    PlaybackNote {
        start_frame: s,
        end_frame: e,
        pitch: p,
        velocity: v,
    }
}

struct Rig {
    events: Vec<MidiOutEvent>,
    scratch: Vec<(i64, [u8; 3])>,
    dropped: u64,
}

impl Rig {
    fn new() -> Rig {
        Rig {
            events: Vec::with_capacity(256),
            scratch: Vec::with_capacity(256),
            dropped: 0,
        }
    }
    fn block(&mut self, t: &mut OutTrack, pos: i64, n: usize) -> Vec<[u8; 3]> {
        self.events.clear();
        let mut s = Sink {
            events: &mut self.events,
            dropped: &mut self.dropped,
        };
        t.collect(pos, n, i64::MAX / 4, &mut self.scratch, &mut s);
        self.events.iter().map(|e| e.bytes).collect()
    }
    fn release(&mut self, t: &mut OutTrack) -> Vec<[u8; 3]> {
        self.events.clear();
        let mut s = Sink {
            events: &mut self.events,
            dropped: &mut self.dropped,
        };
        t.release(&mut s);
        self.events.iter().map(|e| e.bytes).collect()
    }
}

#[test]
fn a_note_is_started_and_ended_on_the_tracks_channel_in_the_right_blocks() {
    let mut t = OutTrack::new(1, 0, 5, vec![note(100, 300, 60, 100.0 / 127.0)], vec![]);
    let mut r = Rig::new();
    assert!(
        r.block(&mut t, 0, 100).is_empty(),
        "first block: a jump with nothing held sends nothing"
    );
    assert_eq!(r.block(&mut t, 100, 100), vec![[0x94, 60, 100]]);
    assert!(t.holds_notes());
    assert!(r.block(&mut t, 200, 50).is_empty());
    assert_eq!(r.block(&mut t, 250, 100), vec![[0x84, 60, 0]]);
    assert!(!t.holds_notes());
}

#[test]
fn a_jump_releases_the_held_notes_sends_all_notes_off_and_chases_the_controllers() {
    let ctl = |f, d1, d2| OutControl {
        frame: f,
        status: 0xB0,
        d1,
        d2,
    };
    let mut t = OutTrack::new(
        1,
        0,
        1,
        vec![note(0, 1000, 64, 0.5)],
        vec![ctl(10, 7, 90), ctl(20, 7, 50), ctl(5000, 11, 80)],
    );
    let mut r = Rig::new();
    r.block(&mut t, 0, 100);
    assert!(t.holds_notes());
    // seek to 6000; at one frame the original orders controllers first, then the releases (as `collectMidiFrom`)
    let e = r.block(&mut t, 6000, 100);
    assert_eq!(
        e,
        vec![[0xB0, 7, 50], [0xB0, 11, 80], [0x80, 64, 0], [0xB0, 123, 0]]
    );
}

#[test]
fn controllers_inside_the_block_come_before_the_note_at_the_same_frame() {
    let c = OutControl {
        frame: 50,
        status: 0xE0,
        d1: 0,
        d2: 64,
    };
    let mut t = OutTrack::new(1, 0, 1, vec![note(50, 90, 60, 1.0)], vec![c]);
    let mut r = Rig::new();
    r.block(&mut t, 0, 10);
    let e = r.block(&mut t, 10, 100);
    assert_eq!(e, vec![[0xE0, 0, 64], [0x90, 60, 127], [0x80, 60, 0]]);
}

#[test]
fn release_lets_go_of_every_note_once_each_and_makes_the_next_block_a_jump() {
    let mut t = OutTrack::new(
        1,
        3,
        2,
        vec![note(0, 9999, 60, 0.5), note(0, 9999, 67, 0.5)],
        vec![],
    );
    let mut r = Rig::new();
    r.block(&mut t, 0, 100);
    assert_eq!(r.release(&mut t), vec![[0x81, 60, 0], [0x81, 67, 0]]);
    assert!(r.release(&mut t).is_empty(), "nothing left to release");
}

#[test]
fn the_render_stop_ends_a_note_before_its_own_end() {
    let mut t = OutTrack::new(1, 0, 1, vec![note(10, 5000, 60, 0.5)], vec![]);
    let mut r = Rig::new();
    let mut s = Sink {
        events: &mut r.events,
        dropped: &mut r.dropped,
    };
    t.collect(0, 100, 50, &mut r.scratch, &mut s); // stop = 50: the note-off lands on frame 49, inside this block
    let b: Vec<_> = r.events.iter().map(|e| e.bytes).collect();
    assert_eq!(b, vec![[0x90, 60, 64], [0x80, 60, 0]]);
}

#[test]
fn events_that_do_not_fit_are_dropped_and_counted_never_allocated() {
    let mut t = OutTrack::new(
        1,
        0,
        1,
        vec![note(1, 5, 60, 0.5), note(2, 6, 62, 0.5)],
        vec![],
    );
    let mut r = Rig::new();
    r.events = Vec::with_capacity(2);
    let cap = r.events.capacity();
    let mut s = Sink {
        events: &mut r.events,
        dropped: &mut r.dropped,
    };
    t.collect(0, 100, i64::MAX / 4, &mut r.scratch, &mut s); // 4 messages, room for `cap`
    assert_eq!(r.events.len(), cap);
    assert_eq!(r.events.capacity(), cap, "no reallocation");
    assert_eq!(r.dropped as usize, 4 - cap);
}

#[test]
fn routes_are_interned_once_and_resolve_back() {
    let r = OutRoutes::new();
    let (a, b) = (r.intern("out1"), r.intern("out2"));
    assert_eq!((a, b, r.intern("out1")), (0, 1, 0));
    assert_eq!(r.name(b).as_deref(), Some("out2"));
    assert_eq!(r.name(9), None);
}

fn plugin_block(r: &mut Rig, t: &mut OutTrack, evs: &[crate::HostEvent]) -> Vec<[u8; 3]> {
    r.events.clear();
    let mut s = Sink {
        events: &mut r.events,
        dropped: &mut r.dropped,
    };
    t.plugin_events(evs, &mut s);
    r.events.iter().map(|e| e.bytes).collect()
}

fn he(kind: crate::HostEventKind) -> crate::HostEvent {
    crate::HostEvent {
        offset: 0,
        channel: 9, // the plug-in's own channel is not used: the track's is
        kind,
    }
}

#[test]
fn plug_in_controllers_are_encoded_on_the_tracks_channel_and_state_is_undone_on_release() {
    use crate::HostEventKind as K;
    let mut t = OutTrack::new(1, 0, 3, vec![], vec![]); // 1-based 3 = wire channel 2
    let mut r = Rig::new();
    let got = plugin_block(
        &mut r,
        &mut t,
        &[
            he(K::ControlChange { cc: 64, value: 127 }),
            he(K::ControlChange { cc: 1, value: 5 }),
            he(K::PitchBend { value: 0 }),
            he(K::PitchBend { value: 16383 }),
            he(K::PitchBend { value: 8192 + 1 }),
            he(K::ChannelPressure { value: 33 }),
            he(K::ProgramChange { program: 7 }),
            // key pressure for a note that is not sounding is not sent
            he(K::PolyPressure {
                pitch: 60,
                value: 9,
            }),
            he(K::NoteOn {
                pitch: 60,
                velocity: 1.0,
            }),
            he(K::PolyPressure {
                pitch: 60,
                value: 9,
            }),
        ],
    );
    assert_eq!(
        got,
        vec![
            [0xB2, 64, 127],
            [0xB2, 1, 5],
            [0xE2, 0, 0],
            [0xE2, 0x7f, 0x7f], // 16383: both halves all ones
            [0xE2, 1, 0x40],    // 8193 = 0x2001: low 1, high 0x40
            [0xD2, 33, 0],
            [0xC2, 7, 0],
            [0x92, 60, 127],
            [0xA2, 60, 9],
        ]
    );
    assert!(t.plugin_holds_notes());
    // release: the note, the sustain pedal and the pitch wheel are put back, once
    r.events.clear();
    {
        let mut s = Sink {
            events: &mut r.events,
            dropped: &mut r.dropped,
        };
        t.release_plugin(&mut s);
    }
    let rel: Vec<[u8; 3]> = r.events.iter().map(|e| e.bytes).collect();
    assert_eq!(rel, vec![[0x82, 60, 0], [0xB2, 64, 0], [0xE2, 0, 64]]);
    assert!(!t.plugin_holds_notes());
    // a pedal that was lifted and a wheel that was centred need nothing at release
    plugin_block(
        &mut r,
        &mut t,
        &[
            he(K::ControlChange { cc: 64, value: 127 }),
            he(K::ControlChange { cc: 64, value: 0 }),
            he(K::PitchBend { value: 8192 }),
        ],
    );
    assert!(!t.plugin_holds_notes());
    // out-of-range values are clamped to what MIDI can carry
    let clamped = plugin_block(
        &mut r,
        &mut t,
        &[he(K::ControlChange {
            cc: 200,
            value: 250,
        })],
    );
    assert_eq!(clamped, vec![[0xB2, 127, 127]]);
}

#[test]
fn a_stop_or_a_jump_lets_go_of_the_pedal_and_the_pitch_wheel_the_clips_left() {
    let ctl = |frame, status, d1, d2| OutControl {
        frame,
        status,
        d1,
        d2,
    };
    // pedal down and pitch bent inside the clip, never taken back
    let track = || {
        OutTrack::new(
            1,
            0,
            1,
            vec![],
            vec![ctl(10, 0xB0, 64, 127), ctl(20, 0xE0, 0, 100)],
        )
    };
    let mut r = Rig::new();
    let mut t = track();
    r.block(&mut t, 0, 100);
    assert_eq!(r.release(&mut t), vec![[0xB0, 64, 0], [0xE0, 0, 64]]);
    assert!(r.release(&mut t).is_empty(), "let go only once");
    // a seek back to before them
    let mut t = track();
    r.block(&mut t, 0, 100);
    let e = r.block(&mut t, 0, 5);
    assert!(
        e.contains(&[0xB0, 64, 0]) && e.contains(&[0xE0, 0, 64]),
        "{e:?}"
    );
}

/// The sostenuto pedal holds notes as the sustain pedal does: it is let go at the same places.
#[test]
fn the_sostenuto_pedal_is_let_go_at_a_stop_and_a_jump_and_on_release_of_a_plug_in() {
    use crate::HostEventKind as K;
    let down = OutControl {
        frame: 10,
        status: 0xB0,
        d1: 66,
        d2: 127,
    };
    let mut r = Rig::new();
    let mut t = OutTrack::new(1, 0, 1, vec![], vec![down]);
    r.block(&mut t, 0, 100);
    assert_eq!(r.release(&mut t), vec![[0xB0, 66, 0]]);
    r.block(&mut t, 0, 100);
    let jumped = r.block(&mut t, 0, 5);
    assert!(jumped.contains(&[0xB0, 66, 0]), "{jumped:?}");
    let mut t = OutTrack::new(1, 0, 1, vec![], vec![]);
    let pedal = K::ControlChange { cc: 66, value: 127 };
    plugin_block(&mut r, &mut t, &[he(pedal)]);
    assert!(t.plugin_holds_notes());
    r.events.clear();
    let mut s = Sink {
        events: &mut r.events,
        dropped: &mut r.dropped,
    };
    t.release_plugin(&mut s);
    assert_eq!(r.events[0].bytes, [0xB0, 66, 0]);
    assert!(!t.plugin_holds_notes());
}
