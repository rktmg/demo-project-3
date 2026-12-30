//! The built-in note renderer ("legacy synth"), written from the documented behaviour.
//! A note is a pure function of "frames since its note-on": no voice state, identical for every block size.
//! Sound: fundamental + 2nd (×0.5) + 3rd (×0.25) harmonic normalised by 1/1.75; 4 ms attack; decay from 1.0 to a 0.7 sustain floor
//! (`0.7 + 0.3·exp(−t/0.12 s)`); a release fade of min(30 ms, half the note) ending exactly at note-off; a 10 ms fade before
//! `hard_stop` (loop end / project end). Gain 0.22 × velocity/127. Each frame is computed from the exact formula in f64
//! (the original steps a recurrence re-seeded every 64 frames; results agree to float precision, not bit-exactly).
//! NOT implemented here: Nebula Synth (see `crate::nebula`, used for tracks that carry a Synth card), hosted instruments. Sustain pedal and CC7 / CC10 / CC11 are in `synth_controls`; pitch bend
//! and pressure are for hosted instruments only (as in the original).

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PlaybackNote {
    pub start_frame: i64,
    pub end_frame: i64,
    pub pitch: i32,
    /// 1/127 .. 1.0
    pub velocity: f32,
}

pub fn midi_note_to_hz(pitch: i32) -> f64 {
    440.0 * 2f64.powf((pitch - 69) as f64 / 12.0)
}

/// Clip-relative note (beats) → absolute frames. `None` for notes that must stay silent: pitch outside 0..127, non-finite or
/// non-positive numbers, no length, or starting at/after the clip end. A note running past the clip end is cut there.
pub fn make_playback_note(
    clip_start: f64,
    clip_length: f64,
    note_start: f64,
    note_length: f64,
    pitch: i64,
    velocity: f64,
    bpm: f64,
    rate: f64,
) -> Option<PlaybackNote> {
    let finite = [
        clip_start,
        clip_length,
        note_start,
        note_length,
        bpm,
        rate,
        velocity,
    ]
    .iter()
    .all(|v| v.is_finite());
    if !(0..=127).contains(&pitch)
        || !finite
        || bpm <= 0.0
        || rate <= 0.0
        || note_length <= 0.0
        || note_start < 0.0
        || note_start >= clip_length
    {
        return None;
    }
    let frames = |beats: f64| (beats * 60.0 / bpm * rate).round() as i64;
    let start_frame = frames(clip_start + note_start);
    let end_frame = frames(clip_start + (note_start + note_length).min(clip_length));
    if end_frame <= start_frame {
        return None;
    }
    Some(PlaybackNote {
        start_frame,
        end_frame,
        pitch: pitch as i32,
        velocity: (velocity.round().clamp(1.0, 127.0) as f32) / 127.0,
    })
}

/// Add the note's samples for `[chunk_start, chunk_start + frames)` into `left`/`right` (index 0 = `chunk_start`).
pub fn render_note(
    n: &PlaybackNote,
    rate: f64,
    chunk_start: i64,
    frames: usize,
    hard_stop: i64,
    left: &mut [f32],
    right: &mut [f32],
) {
    let len = n.end_frame - n.start_frame;
    if len <= 0 || frames == 0 || !(rate > 0.0) {
        return;
    }
    let from = chunk_start.max(n.start_frame);
    let to = (chunk_start + frames as i64).min(n.end_frame.min(hard_stop));
    if to <= from {
        return;
    }
    let step = std::f64::consts::TAU * midi_note_to_hz(n.pitch.clamp(0, 127)) / rate;
    let attack = (0.004 * rate).max(1.0) as f32;
    let release = (0.030 * rate).min(len as f64 * 0.5).max(1.0) as f32;
    let stop_fade = (0.010 * rate).max(1.0) as f32;
    let decay_rate = 1.0 / (0.12 * rate);
    let gain = if n.velocity.is_finite() {
        0.22 * n.velocity.clamp(0.0, 1.0)
    } else {
        0.0
    };
    for f in from..to {
        let rel = f - n.start_frame;
        let phase = step * rel as f64;
        let s = phase.sin() as f32;
        let c = phase.cos() as f32;
        let s2 = 2.0 * s * c;
        let s3 = s * (3.0 - 4.0 * s * s);
        let tone = (s + 0.5 * s2 + 0.25 * s3) * (1.0 / 1.75);
        let decay = (-(rel as f64) * decay_rate).exp() as f32;
        let env = (rel as f32 / attack).min(1.0)
            * (0.7 + 0.3 * decay)
            * ((n.end_frame - f) as f32 / release).min(1.0)
            * ((hard_stop - f) as f32 / stop_fade).min(1.0);
        let v = tone * env * gain;
        let i = (f - chunk_start) as usize;
        left[i] += v;
        right[i] += v;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn note_conversion_rules() {
        let n = make_playback_note(4.0, 4.0, 1.0, 1.0, 69, 127.0, 120.0, 48000.0).unwrap();
        assert_eq!((n.start_frame, n.end_frame), (120000, 144000));
        assert_eq!(n.velocity, 1.0);
        // cut at clip end
        let n = make_playback_note(0.0, 2.0, 1.5, 4.0, 60, 100.0, 120.0, 48000.0).unwrap();
        assert_eq!(n.end_frame, 48000); // clip ends at beat 2 = 1 s
        assert!(make_playback_note(0.0, 2.0, 2.0, 1.0, 60, 100.0, 120.0, 48000.0).is_none()); // starts at clip end
        assert!(make_playback_note(0.0, 2.0, 0.0, 0.0, 60, 100.0, 120.0, 48000.0).is_none());
        assert!(make_playback_note(0.0, 2.0, 0.0, 1.0, 128, 100.0, 120.0, 48000.0).is_none());
        assert!(make_playback_note(0.0, 2.0, 0.0, 1.0, 60, 100.0, 0.0, 48000.0).is_none());
        assert!(make_playback_note(0.0, 2.0, f64::NAN, 1.0, 60, 100.0, 120.0, 48000.0).is_none());
        assert_eq!(
            make_playback_note(0.0, 2.0, 0.0, 1.0, 60, 0.0, 120.0, 48000.0)
                .unwrap()
                .velocity,
            1.0 / 127.0
        );
    }
    #[test]
    fn pitch_table() {
        assert_eq!(midi_note_to_hz(69), 440.0);
        assert!((midi_note_to_hz(81) - 880.0).abs() < 1e-9);
    }
    fn render(n: &PlaybackNote, from: i64, frames: usize, stop: i64) -> Vec<f32> {
        let (mut l, mut r) = (vec![0.0; frames], vec![0.0; frames]);
        render_note(n, 48000.0, from, frames, stop, &mut l, &mut r);
        assert_eq!(l, r);
        l
    }
    #[test]
    fn block_size_invariance_and_exact_end() {
        let n = PlaybackNote {
            start_frame: 100,
            end_frame: 24100,
            pitch: 57,
            velocity: 0.8,
        };
        let whole = render(&n, 0, 30000, i64::MAX);
        let mut pieced = Vec::new();
        for (a, b) in [(0usize, 333usize), (333, 1000), (1333, 7777), (9110, 20890)] {
            pieced.extend(render(&n, a as i64, b, i64::MAX));
        }
        assert_eq!(whole, pieced);
        assert!(whole[..100].iter().all(|x| *x == 0.0));
        assert!(
            whole[24100..].iter().all(|x| *x == 0.0),
            "nothing after note-off"
        );
        assert!(whole[24099].abs() < 1e-3, "fade ends at note-off");
        assert!(whole.iter().any(|x| x.abs() > 0.05));
        assert!(whole.iter().all(|x| x.abs() <= 0.22 * 0.8 + 1e-6));
    }
    #[test]
    fn attack_starts_at_zero_and_hard_stop_cuts() {
        let n = PlaybackNote {
            start_frame: 0,
            end_frame: 48000,
            pitch: 60,
            velocity: 1.0,
        };
        let x = render(&n, 0, 48000, 10000);
        assert_eq!(x[0], 0.0);
        assert!(x[10000..].iter().all(|v| *v == 0.0));
        assert!(x[9999].abs() < 1e-3);
    }
    #[test]
    fn frequency_is_correct() {
        let n = PlaybackNote {
            start_frame: 0,
            end_frame: 48000,
            pitch: 69,
            velocity: 1.0,
        };
        let x = render(&n, 0, 48000, i64::MAX);
        // count positive-going zero crossings of the fundamental-dominated signal in 0.5 s → ~220 for 440 Hz
        let mut z = 0i32;
        for i in 1..24000 {
            if x[i - 1] <= 0.0 && x[i] > 0.0 {
                z += 1;
            }
        }
        assert!((z - 220).abs() <= 2, "{z}");
    }
}
