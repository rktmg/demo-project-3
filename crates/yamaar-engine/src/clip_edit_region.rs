//! Region editing of an audio clip's segments (copy / remove / insert / crop / reverse), ported from the JUCE v12
//! `Engine/AudioEdit.cpp` (`copyRange`, `removeRange`, `insertSegments`, `cropTo`, `setReverse`, `sanitizeClipEdit`,
//! `fileAtAssembled`). All ranges are in assembled time; warp markers and the downbeat move with the audio.
//! Compared with the original's own output in `tests/region_reference.rs`.
//! Not ported: `clipEditKey` / `clipEditTimingKey` (a render-cache key; the Rust renderer has no such cache).
use crate::clip_edit::ClipEdit;

const TINY: f64 = 1.0e-9;

/// One piece of the file, in file seconds.
pub type Segment = (f64, f64);

fn seg_len(s: &Segment) -> f64 {
    if s.1 > s.0 {
        s.1 - s.0
    } else {
        0.0
    }
}

fn clampd(v: f64, lo: f64, hi: f64, fallback: f64) -> f64 {
    if v.is_finite() {
        v.clamp(lo, hi)
    } else {
        fallback
    }
}

fn extract(segs: &[Segment], from: f64, to: f64) -> Vec<Segment> {
    let mut out = Vec::new();
    let mut pos = 0.0;
    for s in segs {
        let len = seg_len(s);
        let a = from.max(pos);
        let b = to.min(pos + len);
        if b - a > TINY {
            out.push((s.0 + (a - pos), s.0 + (b - pos)));
        }
        pos += len;
    }
    out
}

fn append_merged(out: &mut Vec<Segment>, add: &[Segment]) {
    for s in add {
        if seg_len(s) <= TINY {
            continue;
        }
        match out.last_mut() {
            Some(last) if (last.1 - s.0).abs() < 1.0e-7 => last.1 = s.1,
            _ => out.push(*s),
        }
    }
}

/// Starts an edit for a clip that plays `[offset, offset + seconds)` of its file.
pub fn make_clip_edit(offset: f64, played: f64, file_duration: f64) -> ClipEdit {
    let from = if offset.is_finite() {
        offset.max(0.0)
    } else {
        0.0
    };
    let mut to = from
        + if played.is_finite() {
            played.max(0.0)
        } else {
            0.0
        };
    if file_duration > 0.0 {
        to = to.min(file_duration);
    }
    ClipEdit {
        segments: if to > from { vec![(from, to)] } else { vec![] },
        reverse: false,
        tempo_sync: false,
        source_bpm: 0.0,
        warp_markers: vec![],
        downbeat_seconds: 0.0,
        pitch_semitones: 0.0,
        stretch_ratio: 1.0,
        gain_db: 0.0,
        fade_in_seconds: 0.0,
        fade_out_seconds: 0.0,
        fade_in_curve: 0.0,
        fade_out_curve: 0.0,
        anti_alias_pitch: false,
    }
}

impl ClipEdit {
    fn to_play_order(&self, from: f64, to: f64) -> (f64, f64) {
        let len = self.assembled_length();
        let mut from = from.clamp(0.0, len);
        let mut to = to.clamp(0.0, len);
        if to < from {
            std::mem::swap(&mut from, &mut to);
        }
        if self.reverse {
            (len - to, len - from)
        } else {
            (from, to)
        }
    }

    fn sort_markers(&mut self) {
        self.warp_markers = self.sanitize_markers();
    }

    fn beat_at(&self, r: f64) -> f64 {
        self.beat_at_assembled(&self.warp_markers, r)
    }

    /// Values in range, segments inside the file and not empty, markers sorted and strictly increasing.
    /// Returns true if something had to be changed.
    pub fn sanitize(&mut self, file_duration: f64) -> bool {
        let before = self.clone();
        let mut segs: Vec<Segment> = Vec::new();
        for s in &self.segments {
            if !s.0.is_finite() || !s.1.is_finite() {
                continue;
            }
            let start = s.0.max(0.0);
            let end = if file_duration > 0.0 {
                s.1.min(file_duration)
            } else {
                s.1
            };
            if end - start > 1.0e-5 {
                segs.push((start, end));
            }
        }
        self.segments = segs;
        self.source_bpm = if self.source_bpm > 0.0 {
            clampd(self.source_bpm, 20.0, 300.0, 0.0)
        } else {
            0.0
        };
        self.pitch_semitones = clampd(self.pitch_semitones, -24.0, 24.0, 0.0);
        self.gain_db = clampd(self.gain_db, -60.0, 24.0, 0.0);
        let len = self.assembled_length();
        self.downbeat_seconds = clampd(self.downbeat_seconds, 0.0, len, 0.0);
        self.fade_in_seconds = clampd(self.fade_in_seconds, 0.0, 1.0e6, 0.0);
        self.fade_out_seconds = clampd(self.fade_out_seconds, 0.0, 1.0e6, 0.0);
        self.fade_in_curve = clampd(self.fade_in_curve, -1.0, 1.0, 0.0);
        self.fade_out_curve = clampd(self.fade_out_curve, -1.0, 1.0, 0.0);
        self.sort_markers();
        *self != before
    }

    /// Which file second plays at assembled second `r`.
    pub fn file_at_assembled(&self, r: f64) -> f64 {
        let len = self.assembled_length();
        let mut a = r.clamp(0.0, len);
        if self.reverse {
            a = len - a;
        }
        let mut pos = 0.0;
        for s in &self.segments {
            let l = seg_len(s);
            if a <= pos + l {
                return s.0 + (a - pos);
            }
            pos += l;
        }
        self.segments.last().map_or(0.0, |s| s.1)
    }

    /// The pieces covering `[from, to)` in play order (reverse respected).
    pub fn copy_range(&self, from: f64, to: f64) -> Vec<Segment> {
        let (a, b) = self.to_play_order(from, to);
        extract(&self.segments, a, b)
    }

    pub fn remove_range(&mut self, from: f64, to: f64) {
        let len = self.assembled_length();
        let r0 = from.min(to).clamp(0.0, len);
        let r1 = from.max(to).clamp(0.0, len);
        if r1 - r0 <= TINY {
            return;
        }
        let removed_beats = self.beat_at(r1) - self.beat_at(r0);
        let (a0, a1) = self.to_play_order(r0, r1);
        let mut segs = Vec::new();
        append_merged(&mut segs, &extract(&self.segments, 0.0, a0));
        append_merged(&mut segs, &extract(&self.segments, a1, len));
        self.segments = segs;

        let mut kept = Vec::new();
        for &(mut s, mut b) in &self.warp_markers {
            if s > r0 && s < r1 {
                continue;
            }
            if s >= r1 {
                s -= r1 - r0;
                b -= removed_beats;
            }
            kept.push((s, b));
        }
        self.warp_markers = kept;
        if self.downbeat_seconds >= r1 {
            self.downbeat_seconds -= r1 - r0;
        } else if self.downbeat_seconds > r0 {
            self.downbeat_seconds = r0;
        }
        self.sort_markers();
    }

    /// Inserts `pieces` (play order) at assembled second `at`.
    pub fn insert_segments(&mut self, at: f64, pieces: &[Segment]) {
        let len = self.assembled_length();
        let add: f64 = pieces.iter().map(seg_len).sum();
        if add <= TINY {
            return;
        }
        let r = at.clamp(0.0, len);
        let a = if self.reverse { len - r } else { r };
        let mut segs = Vec::new();
        append_merged(&mut segs, &extract(&self.segments, 0.0, a));
        append_merged(&mut segs, pieces);
        append_merged(&mut segs, &extract(&self.segments, a, len));
        self.segments = segs;

        let bps = if self.source_bpm > 0.0 {
            self.source_bpm / 60.0
        } else {
            2.0
        };
        let added_beats = add * bps;
        for m in &mut self.warp_markers {
            if m.0 >= r {
                m.0 += add;
                m.1 += added_beats;
            }
        }
        if self.downbeat_seconds >= r && self.downbeat_seconds > 0.0 {
            self.downbeat_seconds += add;
        }
        self.sort_markers();
    }

    pub fn crop_to(&mut self, from: f64, to: f64) {
        let len = self.assembled_length();
        let r0 = from.min(to).clamp(0.0, len);
        let r1 = from.max(to).clamp(0.0, len);
        if r1 - r0 <= TINY {
            return;
        }
        let cut_beats = self.beat_at(r0);
        let (a0, a1) = self.to_play_order(r0, r1);
        let mut segs = Vec::new();
        append_merged(&mut segs, &extract(&self.segments, a0, a1));
        self.segments = segs;
        self.warp_markers = self
            .warp_markers
            .iter()
            .filter(|m| m.0 > r0 && m.0 < r1)
            .map(|m| (m.0 - r0, m.1 - cut_beats))
            .collect();
        self.downbeat_seconds = (self.downbeat_seconds - r0).clamp(0.0, r1 - r0);
        self.sort_markers();
    }

    /// Turns reverse on or off; markers and the downbeat are mirrored with the audio (turning it back restores them).
    pub fn set_reverse(&mut self, on: bool) {
        if self.reverse == on {
            return;
        }
        let len = self.assembled_length();
        let total = self.beat_at(len);
        let mut mirrored: Vec<(f64, f64)> = Vec::new();
        for m in self.warp_markers.iter().rev() {
            if m.0 < len - 1.0e-9 {
                mirrored.push((len - m.0, total - m.1));
            }
        }
        if let Some(first) = self.warp_markers.first() {
            let bps = if self.source_bpm > 0.0 {
                self.source_bpm / 60.0
            } else {
                2.0
            };
            if first.0 > 1.0e-9 && (first.1 / first.0 - bps).abs() > 1.0e-9 {
                mirrored.push((len, total));
            }
        }
        self.warp_markers = mirrored;
        self.reverse = on;
        self.sort_markers();
        self.downbeat_seconds = (len - self.downbeat_seconds).clamp(0.0, len);
    }
}
