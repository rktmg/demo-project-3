//! MIDI file export: the written bytes are read back and compared with the song (the original's own check), the existing
//! reader sees the same notes, and a damaged file / a different song is detected. AUTOMATED. Byte-identity with the file
//! `juce::MidiFile` would write is UNVERIFIED (JUCE is not available here).

use yamaar_midi::read_smf;
use yamaar_midi::smf_write::*;
use yamaar_midi::types::{ControlEvent, ControlKind, Note};

fn song() -> SmfSong {
    let notes = |base: i32| -> Vec<Note> {
        (0..8)
            .map(|i| Note {
                id: i,
                pitch: base + i * 2,
                start: i as f64 * 0.5 + 0.0005,
                length: 0.4,
                velocity: 60 + i * 5,
                selected: false,
            })
            .collect()
    };
    SmfSong {
        name: "Neon Skyline".into(),
        bpm: 128.0,
        tempos: Vec::new(),
        sig_num: 7,
        sig_den: 8,
        tracks: vec![
            SmfTrack {
                name: "Keys".into(),
                channel: 1,
                notes: notes(60),
                controls: vec![
                    ControlEvent {
                        id: 1,
                        kind: ControlKind::CC,
                        number: 64,
                        beat: 0.0,
                        value: 127,
                        selected: false,
                    },
                    ControlEvent {
                        id: 2,
                        kind: ControlKind::PitchBend,
                        number: 0,
                        beat: 1.0,
                        value: -4096,
                        selected: false,
                    },
                    ControlEvent {
                        id: 3,
                        kind: ControlKind::ChannelPressure,
                        number: 0,
                        beat: 2.0,
                        value: 50,
                        selected: false,
                    },
                    ControlEvent {
                        id: 4,
                        kind: ControlKind::PolyPressure,
                        number: 62,
                        beat: 2.5,
                        value: 33,
                        selected: false,
                    },
                ],
            },
            SmfTrack {
                name: "Bass".into(),
                channel: 10,
                notes: notes(36),
                controls: vec![],
            },
        ],
    }
}

#[test]
fn the_written_file_reads_back_as_the_song() {
    let s = song();
    let bytes = build_midi_file(&s);
    assert_eq!(&bytes[..4], b"MThd");
    assert_eq!(compare_midi_file(&bytes, &s), "");
    let parts = read_smf(&bytes, "x.mid").unwrap();
    assert_eq!(parts.len(), 2);
    assert_eq!(parts[0].name, "Keys");
    assert_eq!(parts[0].notes.len(), 8);
    assert_eq!(parts[1].notes[3].pitch, 42);
    assert!((parts[0].notes[2].start - (1.0 + 0.0005)).abs() < 1.0 / 960.0);
}

#[test]
fn a_different_song_or_a_damaged_file_is_reported() {
    let s = song();
    let bytes = build_midi_file(&s);
    let mut other = s.clone();
    other.tracks[0].notes[3].velocity += 1;
    assert!(compare_midi_file(&bytes, &other).contains("differs"));
    let mut other = s.clone();
    other.bpm = 90.0;
    assert!(compare_midi_file(&bytes, &other).contains("tempo"));
    let mut other = s.clone();
    other.sig_den = 4;
    assert!(compare_midi_file(&bytes, &other).contains("time signature"));
    assert!(!compare_midi_file(&bytes[..bytes.len() - 20], &s).is_empty());
    assert!(!compare_midi_file(b"nope", &s).is_empty());
}

#[test]
fn write_midi_file_writes_verifies_and_creates_folders() {
    let dir = std::env::temp_dir().join(format!("yamaar-smf-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let target = dir.join("deep/er/song.mid");
    assert_eq!(write_midi_file(&song(), &target), "");
    assert!(std::fs::metadata(&target).unwrap().len() > 100);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn simultaneous_events_order_controllers_then_offs_then_ons() {
    let s = SmfSong {
        name: "t".into(),
        bpm: 120.0,
        tempos: Vec::new(),
        sig_num: 4,
        sig_den: 4,
        tracks: vec![SmfTrack {
            name: "a".into(),
            channel: 3,
            notes: vec![
                Note {
                    pitch: 60,
                    start: 0.0,
                    length: 1.0,
                    velocity: 100,
                    ..Default::default()
                },
                Note {
                    pitch: 62,
                    start: 1.0,
                    length: 1.0,
                    velocity: 90,
                    ..Default::default()
                },
            ],
            controls: vec![ControlEvent {
                id: 1,
                kind: ControlKind::CC,
                number: 1,
                beat: 1.0,
                value: 10,
                selected: false,
            }],
        }],
    };
    let b = build_midi_file(&s);
    // find the three events at tick 960 of the track: CC (0xB2), note-off (0x82), note-on (0x92), in that order
    let pos = |needle: &[u8]| b.windows(needle.len()).position(|w| w == needle).unwrap();
    let (cc, off, on) = (pos(&[0xB2, 1, 10]), pos(&[60, 0]), pos(&[0x92, 62, 90]));
    assert!(cc < off && off < on, "{cc} {off} {on}");
    assert_eq!(compare_midi_file(&b, &s), "");
}

#[test]
fn tempo_changes_are_written_at_their_beats() {
    let mut s = song();
    s.tempos = vec![(16.0, 90.0), (200.0, 174.5)];
    let bytes = build_midi_file(&s);
    assert_eq!(compare_midi_file(&bytes, &s), "");
    s.tempos[0].1 = 91.0;
    assert!(compare_midi_file(&bytes, &s).contains("tempo"));
    s.tempos.clear();
    assert!(compare_midi_file(&bytes, &s).contains("tempo"));
}
