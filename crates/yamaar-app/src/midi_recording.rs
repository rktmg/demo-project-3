//! MIDI recording (the application's side): while the Record button is on, the note messages that MIDI devices deliver
//! are stamped with the timeline position at the moment they arrive and collected by a `MidiRecorder`.
//!
//! The stamp is the transport's audible position when the message reaches the application, not a sample-exact time
//! inside the audio block (the original stamps with the start of the audio block, so its precision is similar). Only
//! messages from MIDI devices are recorded; keys of the computer keyboard and the on-screen piano are not (as in the
//! original, where only device events are recorded).

use std::sync::{Arc, Mutex};
use yamaar_engine::midi_recorder::{Finished, MidiRecorder};

/// Where "now" is on the timeline in beats; `None` while the transport is not rolling (nothing is recorded then).
pub type BeatNow = Box<dyn Fn() -> Option<f64> + Send + Sync>;

/// What the MIDI reader threads see while a recording runs.
pub struct MidiTap {
    recorder: Mutex<MidiRecorder>,
    tracks: Vec<i64>,
    beat_now: BeatNow,
}

impl MidiTap {
    /// One channel message from a device: notes and controllers (CC, pitch bend, pressure) go to every armed MIDI track that
    /// `hears` it (its own input choice); program change and the rest are not recorded.
    pub fn hear(&self, status: u8, d1: u8, d2: u8, hears: &dyn Fn(i64) -> bool) {
        if !matches!(status & 0xF0, 0x80 | 0x90 | 0xA0 | 0xB0 | 0xD0 | 0xE0) {
            return;
        }
        let Some(beat) = (self.beat_now)() else {
            return;
        };
        let mut r = self.recorder.lock().unwrap_or_else(|e| e.into_inner());
        for &track in self.tracks.iter().filter(|t| hears(**t)) {
            r.push(track, status, d1, d2, beat);
        }
    }
}

/// A MIDI recording in progress.
pub struct MidiRecording {
    tap: Arc<MidiTap>,
}

impl MidiRecording {
    /// `tracks`: the armed MIDI tracks; `from_beats` the playhead; `punch` / `loop_end` as in `MidiRecorder::new`.
    pub fn start(
        tracks: Vec<i64>,
        from_beats: f64,
        punch: Option<(f64, f64)>,
        loop_end: Option<f64>,
        beat_now: BeatNow,
    ) -> MidiRecording {
        MidiRecording {
            tap: Arc::new(MidiTap {
                recorder: Mutex::new(MidiRecorder::new(from_beats, punch, loop_end)),
                tracks,
                beat_now,
            }),
        }
    }

    /// What the device threads call `hear` on.
    pub fn tap(&self) -> Arc<MidiTap> {
        self.tap.clone()
    }

    /// Ends the recording at `stop_beat`. Call after the tap was taken away from the device threads.
    pub fn finish(self, stop_beat: f64) -> Finished {
        let mut r = self.tap.recorder.lock().unwrap_or_else(|e| e.into_inner());
        let recorder = std::mem::replace(&mut *r, MidiRecorder::new(0.0, None, None));
        recorder.finish(stop_beat)
    }
}
