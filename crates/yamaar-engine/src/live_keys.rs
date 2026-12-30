//! The built-in note sound played by keys instead of a clip: a fixed pool of voices, voice stealing, a 30 ms release, the sustain pedal and
//! the level controllers, as [`crate::legacy_synth`] and [`crate::synth_controls`] play them in a clip. Playing allocates nothing.

use crate::legacy_synth::{render_note, PlaybackNote};
use crate::synth_controls::synth_level;

pub const MAX_VOICES: usize = 32;
const HELD: i64 = i64::MAX / 4;

#[derive(Clone, Copy)]
struct Voice {
    active: bool,
    /// The key is up; the pedal holds the note.
    pedal: bool,
    note: PlaybackNote,
}

pub struct LiveKeys {
    voices: [Voice; MAX_VOICES],
    release_frames: i64,
    pedal: bool,
    /// CC7, CC11, CC10.
    level: (i64, i64, i64),
    /// The gains they make, and those the last block ended with.
    gains: (f32, f32),
    last: (f32, f32),
}

impl LiveKeys {
    pub fn new(sample_rate: f64) -> LiveKeys {
        let idle = Voice {
            active: false,
            pedal: false,
            note: PlaybackNote {
                start_frame: 0,
                end_frame: 0,
                pitch: 0,
                velocity: 0.0,
            },
        };
        LiveKeys {
            voices: [idle; MAX_VOICES],
            release_frames: (0.030 * sample_rate).round().max(1.0) as i64,
            pedal: false,
            level: (100, 127, 64),
            gains: (1.0, 1.0),
            last: (1.0, 1.0),
        }
    }

    /// `velocity` from 0 to 1; 0 is a note-off.
    pub fn press(&mut self, pitch: u8, velocity: f32, now: i64) {
        if velocity <= 0.0 {
            return self.release(pitch, now);
        }
        for i in 0..MAX_VOICES {
            if self.voices[i].active && self.voices[i].note.pitch == i32::from(pitch) {
                self.end(i, now); // the same key again
            }
        }
        let free = self.voices.iter().position(|v| !v.active);
        let oldest = || {
            let all = self.voices.iter().enumerate();
            all.min_by_key(|(_, v)| v.note.start_frame).map(|(i, _)| i)
        };
        let slot = free.or_else(oldest).unwrap_or(0);
        self.voices[slot] = Voice {
            active: true,
            pedal: false,
            note: PlaybackNote {
                start_frame: now,
                end_frame: HELD,
                pitch: i32::from(pitch),
                velocity: velocity.clamp(1.0 / 127.0, 1.0),
            },
        };
    }

    pub fn release(&mut self, pitch: u8, now: i64) {
        for i in 0..MAX_VOICES {
            let v = &mut self.voices[i];
            if !v.active || v.note.pitch != i32::from(pitch) {
                continue;
            }
            if self.pedal {
                v.pedal = true;
            } else {
                self.end(i, now);
            }
        }
    }

    /// Lets go of every key, whatever the pedal does.
    pub fn release_all(&mut self, now: i64) {
        self.pedal = false;
        for i in 0..MAX_VOICES {
            self.end(i, now);
        }
    }

    /// Sustain pedal (CC64), level (CC7, CC11, CC10), All Sound Off (CC120) and All Notes Off (CC123, which the pedal
    /// still holds); any other controller does nothing.
    pub fn control(&mut self, cc: u8, value: u8, now: i64) {
        let value = i64::from(value);
        match cc {
            64 => {
                self.pedal = value >= 64;
                for i in 0..MAX_VOICES {
                    if !self.pedal && self.voices[i].pedal {
                        self.end(i, now);
                    }
                }
            }
            120 => self.release_all(now),
            123 => {
                for i in 0..MAX_VOICES {
                    if self.voices[i].active && self.pedal {
                        self.voices[i].pedal = true;
                    } else {
                        self.end(i, now);
                    }
                }
            }
            7 => self.level.0 = value,
            11 => self.level.1 = value,
            10 => self.level.2 = value,
            _ => return,
        }
        let (volume, expression, pan) = self.level;
        self.gains = synth_level(volume, expression, pan);
    }

    fn end(&mut self, i: usize, now: i64) {
        let v = &mut self.voices[i];
        v.pedal = false;
        if v.active && v.note.end_frame == HELD {
            v.note.end_frame = now + self.release_frames;
        }
    }

    /// Adds the sound of the frames from `now` on to `l` / `r` (one length). True when a voice sounded.
    pub fn render(&mut self, rate: f64, now: i64, l: &mut [f32], r: &mut [f32]) -> bool {
        const PIECE: usize = 64;
        let mut any = false;
        for v in self.voices.iter_mut().filter(|v| v.active) {
            v.active = v.note.end_frame > now;
            any |= v.active;
        }
        let (from, to) = (self.last, self.gains);
        self.last = to;
        if !any {
            return false;
        }
        let n = l.len().min(r.len());
        if from == (1.0, 1.0) && to == from {
            for v in self.voices.iter().filter(|v| v.active) {
                render_note(&v.note, rate, now, n, i64::MAX, l, r);
            }
            return true;
        }
        // the level moves in a straight line over the block, so that a turned knob does not click
        let mut done = 0;
        while done < n {
            let k = PIECE.min(n - done);
            let (mut a, mut b) = ([0.0f32; PIECE], [0.0f32; PIECE]);
            for v in self.voices.iter().filter(|v| v.active) {
                let at = now + done as i64;
                render_note(&v.note, rate, at, k, i64::MAX, &mut a[..k], &mut b[..k]);
            }
            for i in 0..k {
                let t = (done + i + 1) as f32 / n as f32;
                l[done + i] += a[i] * (from.0 + (to.0 - from.0) * t);
                r[done + i] += b[i] * (from.1 + (to.1 - from.1) * t);
            }
            done += k;
        }
        true
    }

    /// Voices that sound.
    pub fn active(&self) -> usize {
        self.voices.iter().filter(|v| v.active).count()
    }

    /// Whether the key `pitch` is down (not only held by the pedal).
    pub fn is_down(&self, pitch: u8) -> bool {
        self.voices.iter().any(|v| {
            v.active && !v.pedal && v.note.end_frame == HELD && v.note.pitch == i32::from(pitch)
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const FS: f64 = 48000.0;

    fn block(k: &mut LiveKeys, now: i64, n: usize) -> (Vec<f32>, Vec<f32>) {
        let (mut l, mut r) = (vec![0.0; n], vec![0.0; n]);
        k.render(FS, now, &mut l, &mut r);
        (l, r)
    }
    fn peak(v: &[f32]) -> f32 {
        v.iter().fold(0.0, |a, x| a.max(x.abs()))
    }

    #[test]
    fn all_notes_off_leaves_what_the_pedal_holds_and_all_sound_off_does_not() {
        for (cc, left) in [(123, 1), (120, 0)] {
            let mut k = LiveKeys::new(FS);
            k.press(69, 0.8, 0);
            k.control(64, 127, 0);
            k.control(cc, 0, 0);
            block(&mut k, 4800, 64);
            assert_eq!(k.active(), left, "CC{cc} with the pedal down");
            k.control(64, 0, 4800);
            block(&mut k, 9600, 64);
            assert_eq!(k.active(), 0);
            k.press(72, 0.8, 9600);
            k.control(cc, 0, 9600);
            block(&mut k, 14400, 64);
            assert_eq!(k.active(), 0, "CC{cc}");
        }
    }

    #[test]
    fn a_note_sounds_until_30_ms_after_its_key_is_up() {
        let mut k = LiveKeys::new(FS);
        k.press(69, 0.8, 0);
        assert!(peak(&block(&mut k, 0, 512).0) > 0.01);
        assert!(k.is_down(69) && k.active() == 1);
        k.release(69, 512);
        // 30 ms = 1440 frames
        let (l, _) = block(&mut k, 512, 2000);
        assert!(l[1440..].iter().all(|x| *x == 0.0));
        assert!(l[1430].abs() < 5e-3);
        block(&mut k, 2512, 16);
        assert_eq!(k.active(), 0);
    }

    #[test]
    fn the_oldest_voice_gives_way() {
        let mut k = LiveKeys::new(FS);
        for i in 0..MAX_VOICES as i64 {
            k.press(30 + i as u8, 0.7, i);
        }
        assert_eq!(k.active(), MAX_VOICES);
        k.press(100, 0.7, 1000);
        assert_eq!(k.active(), MAX_VOICES);
        assert!(!k.is_down(30) && k.is_down(100) && k.is_down(31));
    }

    #[test]
    fn velocity_zero_is_a_note_off_and_the_same_key_again_ends_the_old_note() {
        let mut k = LiveKeys::new(FS);
        k.press(60, 0.6, 0);
        k.press(60, 0.0, 100);
        assert!(!k.is_down(60) && k.active() == 1);
        k.press(62, 0.6, 200);
        k.press(62, 0.6, 300);
        assert_eq!((k.active(), k.is_down(62)), (3, true));
        k.release_all(400);
        assert!(!k.is_down(62));
    }

    #[test]
    fn the_pedal_holds_notes_until_it_comes_up() {
        let mut k = LiveKeys::new(FS);
        k.press(60, 0.6, 0);
        k.control(64, 127, 10);
        k.release(60, 20);
        assert!(!k.is_down(60));
        assert!(peak(&block(&mut k, 48_000, 256).0) > 0.01, "a second later");
        k.press(64, 0.6, 49_000); // still down when the pedal comes up
        k.control(64, 0, 50_000);
        block(&mut k, 52_000, 16);
        assert_eq!(k.active(), 1);
        assert!(k.is_down(64));
        // all notes off beats the pedal
        k.control(64, 127, 53_000);
        k.release_all(53_000);
        block(&mut k, 55_000, 16);
        assert_eq!(k.active(), 0);
    }

    #[test]
    fn volume_and_pan_follow_the_controllers_without_a_jump() {
        let mut k = LiveKeys::new(FS);
        k.press(60, 1.0, 0);
        let full = peak(&block(&mut k, 24_000, 512).0);
        k.control(7, 0, 24_512);
        let (l, _) = block(&mut k, 24_512, 512);
        let step = l.windows(2).fold(0.0f32, |a, w| a.max((w[1] - w[0]).abs()));
        assert!(peak(&l[..64]) > 0.5 * full && peak(&l[500..]) < 0.05 * full);
        assert!(step < 0.2 * full, "no click: {step}");
        assert_eq!(peak(&block(&mut k, 25_024, 256).0), 0.0);
        k.control(7, 100, 25_280);
        k.control(10, 127, 25_280);
        block(&mut k, 25_280, 256);
        let (l, r) = block(&mut k, 25_536, 512);
        assert!(peak(&l) < 1e-6 && (peak(&r) - full).abs() < 0.05 * full);
    }
}
