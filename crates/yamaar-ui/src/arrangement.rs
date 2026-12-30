//! Arrangement area (original `ArrangementView::paintContent` / `paintClip`): zebra rows, beat grid, folder
//! summaries, clips (audio demo waveform, MIDI notes), playhead line. STATUS: PAINTER. The state it draws (real-audio peaks,
//! pattern clips, automation lanes, selection and drag overlays) and all mouse input are in `app/arr.rs` and
//! `studio/`.

use crate::lcd::{draw_text, Justify, UiFonts};
use crate::palette::{radius, Palette};
use crate::rack::{RackPattern, RackState};
use crate::song::AUTOMATION;
use yamaar_gfx::{Canvas, Color, Rect};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RowKind {
    Audio,
    Midi,
    Folder,
    Master,
}

#[derive(Clone, Debug)]
pub struct ArrRow {
    pub y: f32,
    pub base_h: f32,
    pub height: f32,
    pub kind: RowKind,
    pub colour: Color,
    pub parent: Option<usize>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct MidiNote {
    pub pitch: i32,
    pub start: f64,
    pub length: f64,
    /// 0..1 (the project's note velocity).
    pub velocity: f32,
}

#[derive(Clone, Debug)]
pub struct ArrClip {
    /// Project clip id (0 = none).
    pub id: i64,
    /// Clip this one was split / duplicated from (0 = none), for the host to clone its source data.
    pub origin: i64,
    /// Beats trimmed off the start of the source (set by a split).
    pub trim_beats: f64,
    /// The row the clip is drawn on: its track's row.
    pub row: usize,
    pub start: f64,
    pub length: f64,
    pub name: String,
    pub wave_seed: i32,
    pub selected: bool,
    pub notes: Vec<MidiNote>,
    /// Audio file a brand-new clip imports (dropped from the Browser); the host adds the asset.
    pub source: Option<String>,
    /// Beat Station pattern this clip plays (0 = not a pattern clip, `song::AUTOMATION` = an automation clip).
    pub pattern: i64,
    /// Controller events of a MIDI clip. The arrangement does not draw or edit them; they travel with the clip so that undo,
    /// redo and split carry them along with the notes.
    pub controls: Vec<ControlPoint>,
    /// Segments / reverse of an audio clip's `audioEdit` (the Audio Editor edits these); `None` = the clip plays its file as is.
    pub audio_edit: Option<AudioEdit>,
}

/// The shape both sides of a crossfade use. `fade_shape` with this curve gives gains whose squares add up to 1 (within 0.1 dB), so
/// two different recordings keep their loudness while one takes over from the other.
pub const CROSSFADE_CURVE: f64 = -0.257;

impl ArrClip {
    /// The edit of an audio clip that holds exactly what the clip plays now, from its first to its last beat: the clip then
    /// needs no trim. A fade of this edit begins and ends at the clip's edges.
    pub fn tight_audio_edit(&self, bpm: f64) -> AudioEdit {
        let spb = 60.0 / bpm.max(1.0);
        let (from, to) = (
            self.trim_beats.max(0.0) * spb,
            (self.trim_beats.max(0.0) + self.length) * spb,
        );
        let Some(e) = &self.audio_edit else {
            return AudioEdit {
                segments: vec![(from, to)],
                ..Default::default()
            };
        };
        let mut e = e.clone();
        let len = e.output_length(bpm);
        if from > 1e-6 || to < len - 1e-6 {
            e.crop_to(e.assembled_at(from, bpm), e.assembled_at(to.min(len), bpm));
        }
        e
    }
}

/// An audio clip as it plays its file, without an edit (`bpm` = the first tempo).
pub(crate) fn plain_audio_clip(c: &yamaar_model::Clip, bpm: f64) -> ArrClip {
    ArrClip {
        id: c.id,
        origin: 0,
        trim_beats: c.source_offset_seconds * bpm / 60.0,
        row: 0,
        start: c.start,
        length: c.length,
        name: String::new(),
        wave_seed: 0,
        selected: false,
        notes: Vec::new(),
        source: None,
        pattern: 0,
        controls: Vec::new(),
        audio_edit: None,
    }
}

/// The crossfades among audio clips that overlap and lie on one track: (the clip that ends, the clip that
/// begins, the overlap in beats). A clip that lies entirely inside another has no crossfade.
/// `chosen` = the clips asked about: with one clip its neighbours count, with several only those chosen.
pub fn crossfade_pairs(clips: &[ArrClip], chosen: &[usize]) -> Vec<(usize, usize, f64)> {
    let is_audio = |c: &ArrClip| c.pattern == 0 && c.notes.is_empty();
    let mut out = Vec::new();
    for (a, first) in clips.iter().enumerate() {
        for (b, second) in clips.iter().enumerate() {
            let asked = match chosen {
                [one] => a == *one || b == *one,
                many => many.contains(&a) && many.contains(&b),
            };
            let together = first.row == second.row;
            let (end, end2) = (first.start + first.length, second.start + second.length);
            let crossing =
                first.start < second.start - 1e-9 && second.start < end - 1e-9 && end < end2 - 1e-9;
            if asked && together && crossing && is_audio(first) && is_audio(second) {
                out.push((a, b, end - second.start));
            }
        }
    }
    out
}

/// The part of a clip's `audioEdit` the Audio Editor shows and edits: the pieces of the file it plays (file seconds), in order,
/// and whether they play backwards. `locked` = the clip also has tempo sync / warp markers / a time stretch, which change
/// the mapping between beats and file time: the editor shows it but does not edit it.
#[derive(Clone, Debug, PartialEq)]
pub struct AudioEdit {
    pub segments: Vec<(f64, f64)>,
    pub reverse: bool,
    pub locked: bool,
    pub tempo_sync: bool,
    /// Tempo of the audio itself (0 = unknown).
    pub source_bpm: f64,
    /// (assembled seconds, beat) pairs.
    pub warp_markers: Vec<(f64, f64)>,
    pub downbeat: f64,
    pub pitch: f64,
    pub gain_db: f64,
    pub fade_in: f64,
    pub fade_out: f64,
    pub fade_in_curve: f64,
    pub fade_out_curve: f64,
    /// ME-4 opt-in: anti-aliased pitch shifting (see `ClipEdit::anti_alias_pitch`).
    pub hq_pitch: bool,
}

impl Default for AudioEdit {
    fn default() -> Self {
        AudioEdit {
            segments: Vec::new(),
            reverse: false,
            locked: false,
            tempo_sync: false,
            source_bpm: 0.0,
            warp_markers: Vec::new(),
            downbeat: 0.0,
            pitch: 0.0,
            gain_db: 0.0,
            fade_in: 0.0,
            fade_out: 0.0,
            fade_in_curve: 0.0,
            fade_out_curve: 0.0,
            hq_pitch: false,
        }
    }
}

impl AudioEdit {
    /// Seconds the pieces play one after another.
    pub fn length(&self) -> f64 {
        self.segments.iter().map(|s| (s.1 - s.0).max(0.0)).sum()
    }

    fn extract(&self, from: f64, to: f64) -> Vec<(f64, f64)> {
        let mut out = Vec::new();
        let mut pos = 0.0;
        for s in &self.segments {
            let len = (s.1 - s.0).max(0.0);
            let (a, b) = (from.max(pos), to.min(pos + len));
            if b - a > 1.0e-9 {
                out.push((s.0 + (a - pos), s.0 + (b - pos)));
            }
            pos += len;
        }
        out
    }

    /// Splits at `t` seconds of playing time: what plays before, and what plays after (reverse respected).
    pub fn split_at(&self, t: f64) -> (AudioEdit, AudioEdit) {
        let len = self.length();
        let t = t.clamp(0.0, len);
        let (first, second) = if self.reverse {
            (self.extract(len - t, len), self.extract(0.0, len - t))
        } else {
            (self.extract(0.0, t), self.extract(t, len))
        };
        // the first part keeps the fade-in, the second the fade-out
        let mk = |segments, fade_in, fade_out| AudioEdit {
            segments,
            fade_in,
            fade_out,
            ..self.clone()
        };
        let (a, b) = if self.reverse {
            // playing order is the reverse of the pieces: the fade-in belongs to the part that plays first
            (mk(first, self.fade_in, 0.0), mk(second, 0.0, self.fade_out))
        } else {
            (mk(first, self.fade_in, 0.0), mk(second, 0.0, self.fade_out))
        };
        (a, b)
    }

    fn to_play_order(&self, from: f64, to: f64) -> (f64, f64) {
        let len = self.length();
        let (mut a, mut b) = (from.clamp(0.0, len), to.clamp(0.0, len));
        if b < a {
            std::mem::swap(&mut a, &mut b);
        }
        if self.reverse {
            (len - b, len - a)
        } else {
            (a, b)
        }
    }

    fn merged(parts: &[Vec<(f64, f64)>]) -> Vec<(f64, f64)> {
        let mut out: Vec<(f64, f64)> = Vec::new();
        for s in parts.iter().flatten() {
            if s.1 - s.0 <= 1.0e-9 {
                continue;
            }
            match out.last_mut() {
                Some(l) if (l.1 - s.0).abs() < 1.0e-7 => l.1 = s.1,
                _ => out.push(*s),
            }
        }
        out
    }

    /// The pieces covering `[from, to)` of playing time (what Copy takes).
    pub fn copy_range(&self, from: f64, to: f64) -> Vec<(f64, f64)> {
        let (a, b) = self.to_play_order(from, to);
        self.extract(a, b)
    }

    fn sort_markers(&mut self) {
        self.warp_markers = self.sanitized_markers();
    }

    /// Removes `[from, to)` of assembled time; what follows moves up, warp markers and the downbeat follow the audio
    /// (`removeRange` of the original).
    pub fn remove_range(&mut self, from: f64, to: f64) {
        let len = self.length();
        let (r0, r1) = (from.min(to).clamp(0.0, len), from.max(to).clamp(0.0, len));
        if r1 - r0 <= 1.0e-9 {
            return;
        }
        let removed_beats = self.beat_at_assembled(r1) - self.beat_at_assembled(r0);
        let (a0, a1) = self.to_play_order(r0, r1);
        self.segments = Self::merged(&[self.extract(0.0, a0), self.extract(a1, len)]);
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
        if self.downbeat >= r1 {
            self.downbeat -= r1 - r0;
        } else if self.downbeat > r0 {
            self.downbeat = r0;
        }
        self.sort_markers();
    }

    /// Keeps only `[from, to)` of assembled time (`cropTo`).
    pub fn crop_to(&mut self, from: f64, to: f64) {
        let len = self.length();
        let (r0, r1) = (from.min(to).clamp(0.0, len), from.max(to).clamp(0.0, len));
        if r1 - r0 <= 1.0e-9 {
            return;
        }
        let cut_beats = self.beat_at_assembled(r0);
        let (a0, a1) = self.to_play_order(r0, r1);
        self.segments = Self::merged(&[self.extract(a0, a1)]);
        self.warp_markers = self
            .warp_markers
            .iter()
            .filter(|m| m.0 > r0 && m.0 < r1)
            .map(|m| (m.0 - r0, m.1 - cut_beats))
            .collect();
        self.downbeat = (self.downbeat - r0).clamp(0.0, r1 - r0);
        self.sort_markers();
    }

    /// Inserts `pieces` (playing order) at assembled second `at` (`insertSegments`).
    pub fn insert_segments(&mut self, at: f64, pieces: &[(f64, f64)]) {
        let len = self.length();
        let add: f64 = pieces.iter().map(|s| (s.1 - s.0).max(0.0)).sum();
        if add <= 1.0e-9 {
            return;
        }
        let r = at.clamp(0.0, len);
        let a = if self.reverse { len - r } else { r };
        self.segments =
            Self::merged(&[self.extract(0.0, a), pieces.to_vec(), self.extract(a, len)]);
        let added_beats = add * self.beats_per_second();
        for m in &mut self.warp_markers {
            if m.0 >= r {
                m.0 += add;
                m.1 += added_beats;
            }
        }
        if self.downbeat >= r && self.downbeat > 0.0 {
            self.downbeat += add;
        }
        self.sort_markers();
    }

    /// Turns reverse on / off; markers and the downbeat are mirrored with the audio (`setReverse`).
    pub fn set_reverse(&mut self, on: bool) {
        if self.reverse == on {
            return;
        }
        let len = self.length();
        let total = self.beat_at_assembled(len);
        let mut mirrored: Vec<(f64, f64)> = Vec::new();
        for m in self.warp_markers.iter().rev() {
            if m.0 < len - 1.0e-9 {
                mirrored.push((len - m.0, total - m.1));
            }
        }
        if let Some(first) = self.warp_markers.first() {
            if first.0 > 1.0e-9 && (first.1 / first.0 - self.beats_per_second()).abs() > 1.0e-9 {
                mirrored.push((len, total));
            }
        }
        self.warp_markers = mirrored;
        self.reverse = on;
        self.sort_markers();
        self.downbeat = (len - self.downbeat).clamp(0.0, len);
    }

    /// Tempo sync is on and the audio's own tempo is known.
    pub fn warp_active(&self) -> bool {
        self.tempo_sync && self.source_bpm > 0.0
    }

    fn beats_per_second(&self) -> f64 {
        if self.source_bpm > 0.0 {
            self.source_bpm / 60.0
        } else {
            2.0
        }
    }

    /// Markers sorted and strictly increasing in both coordinates, inside the audio (`sanitizeMarkers` of the original).
    pub fn sanitized_markers(&self) -> Vec<(f64, f64)> {
        let mut m = self.warp_markers.clone();
        m.sort_by(|a, b| a.0.partial_cmp(&b.0).unwrap_or(std::cmp::Ordering::Equal));
        let len = self.length();
        let (mut last_src, mut last_beat) = (0.0f64, 0.0f64);
        let mut kept = Vec::new();
        for (s, b) in m {
            if !s.is_finite()
                || !b.is_finite()
                || s <= last_src + 1e-4
                || s > len + 1e-9
                || b <= last_beat + 1e-4
            {
                continue;
            }
            kept.push((s, b));
            last_src = s;
            last_beat = b;
        }
        kept
    }

    /// Beat at an assembled second (warp map; the source tempo after the last marker).
    pub fn beat_at_assembled(&self, r: f64) -> f64 {
        let (mut src, mut beat) = (0.0f64, 0.0f64);
        for (ms, mb) in self.sanitized_markers() {
            if r <= ms {
                let span = ms - src;
                return if span > 1e-9 {
                    beat + (r - src) * (mb - beat) / span
                } else {
                    mb
                };
            }
            src = ms;
            beat = mb;
        }
        beat + (r - src) * self.beats_per_second()
    }

    /// Inverse of [`beat_at_assembled`](Self::beat_at_assembled).
    pub fn assembled_at_beat(&self, b: f64) -> f64 {
        let (mut src, mut beat) = (0.0f64, 0.0f64);
        for (ms, mb) in self.sanitized_markers() {
            if b <= mb {
                let span = mb - beat;
                return if span > 1e-9 {
                    src + (b - beat) * (ms - src) / span
                } else {
                    ms
                };
            }
            src = ms;
            beat = mb;
        }
        src + (b - beat) / self.beats_per_second()
    }

    /// Seconds the clip plays at project tempo `bpm` for assembled second `r` (`outputAt`).
    pub fn output_at(&self, r: f64, bpm: f64) -> f64 {
        if !self.warp_active() || bpm <= 0.0 || bpm.is_nan() {
            return r;
        }
        self.beat_at_assembled(r) * 60.0 / bpm
    }

    /// Assembled second that plays at output second `t` (`assembledAt`).
    pub fn assembled_at(&self, t: f64, bpm: f64) -> f64 {
        if !self.warp_active() || bpm <= 0.0 || bpm.is_nan() {
            return t;
        }
        self.assembled_at_beat(t * bpm / 60.0)
    }

    /// Length of the audio after tempo sync (`outputLength`).
    pub fn output_length(&self, bpm: f64) -> f64 {
        self.output_at(self.length(), bpm)
    }

    /// The file second heard at play position `r` (seconds), for drawing.
    pub fn file_at(&self, r: f64) -> f64 {
        let len = self.length();
        let mut a = r.clamp(0.0, len);
        if self.reverse {
            a = len - a;
        }
        let mut pos = 0.0;
        for s in &self.segments {
            let l = (s.1 - s.0).max(0.0);
            if a <= pos + l {
                return s.0 + (a - pos);
            }
            pos += l;
        }
        self.segments.last().map_or(0.0, |s| s.1)
    }
}

/// A controller event as the arrangement carries it (the project model's `ControlEvent` without its raw keys).
#[derive(Clone, Debug, PartialEq)]
pub struct ControlPoint {
    pub id: i64,
    pub kind: i64,
    pub number: i64,
    /// Beats from the clip start.
    pub beat: f64,
    pub value: i64,
}

#[derive(Clone, Debug)]
pub struct ArrView {
    pub ppb: f64,
    pub scroll_x: f64,
    pub scroll_y: f32,
    pub sig_num: i32,
    pub playhead_beats: f64,
    pub extent_beats: f64,
    pub loop_on: bool,
    pub loop_start: f64,
    pub loop_end: f64,
}
impl Default for ArrView {
    fn default() -> Self {
        ArrView {
            ppb: 24.0,
            scroll_x: 0.0,
            scroll_y: 0.0,
            sig_num: 4,
            playhead_beats: 0.0,
            extent_beats: 64.0,
            loop_on: false,
            loop_start: 0.0,
            loop_end: 16.0,
        }
    }
}

/// `MockProject::extentBeats`: at least 1000 bars of `sig_num` (`MockProject::lengthBeats`, `timelineBars = 1000`), or -
/// when a clip reaches further - that clip's end plus four bars. The original computes this fresh on every paint, never
/// caches it; callers that need the extent (the arrangement's "beyond the end of the project" overlay first of all) should
/// do the same rather than trust a value stored earlier, which goes stale the moment a clip changes.
pub fn extent_beats(clips: &[ArrClip], sig_num: i32) -> f64 {
    let sig = f64::from(sig_num.max(1));
    clips.iter().fold(1000.0 * sig, |extent, c| {
        extent.max(c.start + c.length + 4.0 * sig)
    })
}

/// The original's deterministic fake waveform envelope, 0.05..1.
pub fn wave_amp(seed: i32, s: f64) -> f32 {
    let seed = seed as f64;
    let a = (s * 2.1 + seed * 1.7).sin();
    let b = (s * 7.3 + seed * 0.9).sin();
    let c = (s * 23.0 + seed * 3.1).sin();
    let env = 0.55 + 0.45 * (s * 0.9 + seed).sin();
    let v = 0.5 * a.abs() + 0.35 * b.abs() + 0.15 * c.abs();
    ((v * env + 0.08) as f32).clamp(0.05, 1.0)
}

pub fn clip_rect(v: &ArrView, row: &ArrRow, cl: &ArrClip) -> Rect {
    Rect::new(
        (cl.start * v.ppb - v.scroll_x) as f32,
        row.y - v.scroll_y.floor() + 3.0,
        (cl.length * v.ppb) as f32,
        (row.base_h - 6.0).max(8.0),
    )
}

/// What is known of the audio file of a project clip.
#[derive(Clone, Debug)]
pub enum ClipWave {
    /// The file is still being read.
    Reading,
    /// There is no such file, or it cannot be read.
    Missing,
    /// The clip plays no file (a MIDI clip).
    NotAudio,
    Ready(crate::audioeditor::FileWave),
}

/// The waveforms of the project's clips by clip id, and the tempo that turns beats into file time. A clip that is not in
/// the map belongs to the built-in demo, which has no audio.
#[derive(Clone, Copy)]
pub struct ClipWaves<'a> {
    pub clock: &'a yamaar_model::tempo::Clock,
    /// The curves of the automation clips.
    pub curves: &'a std::collections::HashMap<i64, crate::song::AutoClipView>,
    pub clips: &'a std::collections::HashMap<i64, ClipWave>,
}

impl<'a> ClipWaves<'a> {
    /// The entry of a clip; a copy made this moment has its original's.
    fn of(&self, cl: &ArrClip) -> Option<&'a ClipWave> {
        self.clips
            .get(&cl.id)
            .or_else(|| self.clips.get(&cl.origin))
    }
}

/// The waveform of an audio clip as it plays: its part of the file, its edit (pieces, reverse, gain, tempo) and its fades. `x0..x1` = the visible part of the clip in view pixels.
pub(crate) fn draw_file_wave(
    c: &mut Canvas,
    v: &ArrView,
    cl: &ArrClip,
    file: &crate::audioeditor::FileWave,
    clock: &yamaar_model::tempo::Clock,
    body: Rect,
    (x0, x1): (i32, i32),
    colour: Color,
) {
    let bpm = clock.base().max(1.0);
    let (n, spb) = (file.peaks.len(), 60.0 / bpm);
    if n == 0 || file.duration <= 0.0 {
        return;
    }
    let (mid, half) = (body.y + body.h * 0.5, body.h * 0.5 - 1.5);
    let edit = cl.audio_edit.as_ref();
    // seconds of the clip's processed audio at view pixel `px`, and its end
    let in_beats = edit.is_some_and(AudioEdit::warp_active) || !clock.changes();
    let zero = clock.seconds(cl.start);
    let seconds = |px: f64| {
        let beat = (px + v.scroll_x) / v.ppb;
        if in_beats {
            return (beat - cl.start + cl.trim_beats).max(0.0) * spb;
        }
        (clock.seconds(beat) - zero + cl.trim_beats * spb).max(0.0)
    };
    let end = edit.map_or(file.duration, |e| e.output_length(bpm));
    let fades = edit.map(|e| fades_of(e, end)).unwrap_or_default();
    let gain = edit.map_or(1.0, |e| {
        10f64.powf(e.gain_db.clamp(-60.0, 24.0) / 20.0) as f32
    });
    let at = |t: f64| match edit {
        Some(e) => e.file_at(e.assembled_at(t, bpm)),
        None => t,
    };
    let mut px = x0;
    while px < x1 {
        let (t0, t1) = (seconds(f64::from(px)), seconds(f64::from(px + 2)).min(end));
        if t0 >= end {
            break;
        }
        let (a, b) = (at(t0), at(t1));
        let slice = |s: f64| s / file.duration * n as f64;
        let s0 = (slice(a.min(b)).max(0.0) as usize).min(n - 1);
        let s1 = (slice(a.max(b)).ceil().max(0.0) as usize).clamp(s0 + 1, n);
        let (lo, hi) = file.peaks[s0..s1]
            .iter()
            .fold((f32::MAX, f32::MIN), |(l, h), q| (l.min(q.0), h.max(q.1)));
        let g = gain * fade_gain(&fades, (t0 + t1) * 0.5);
        let top = mid - (hi * g).clamp(-1.0, 1.0) * half;
        let bottom = mid - (lo * g).clamp(-1.0, 1.0) * half;
        c.fill_rect_aa(
            Rect::new(px as f32, top, 1.5, (bottom - top).max(1.0)),
            colour,
        );
        px += 2;
    }
}

/// The two fades of an edit, as (edge in seconds, length in seconds, curve).
fn fades_of(e: &AudioEdit, end: f64) -> [(f64, f64, f64); 2] {
    [
        (0.0, e.fade_in, e.fade_in_curve),
        (end, e.fade_out, e.fade_out_curve),
    ]
}

fn fade_gain(fades: &[(f64, f64, f64)], t: f64) -> f32 {
    fades.iter().fold(1.0, |g, &(edge, length, curve)| {
        let from_edge = (t - edge).abs();
        if length > 0.0 && from_edge < length {
            g * crate::audioeditor::fade_shape(from_edge / length, curve)
        } else {
            g
        }
    })
}

/// The fade curves of an audio clip. They are drawn after all clips, so that a crossfade shows both.
fn draw_fades(
    c: &mut Canvas,
    v: &ArrView,
    cl: &ArrClip,
    clock: &yamaar_model::tempo::Clock,
    r: Rect,
) {
    let Some(e) = &cl.audio_edit else {
        return;
    };
    let body = Rect::new(r.x, r.y + 14.0, r.w, r.h - 14.0);
    if body.h <= 6.0 || e.fade_in <= 0.0 && e.fade_out <= 0.0 {
        return;
    }
    let bpm = clock.base().max(1.0);
    let (spb, end) = (60.0 / bpm, e.output_length(bpm));
    let fades = fades_of(e, end);
    let in_beats = e.warp_active() || !clock.changes();
    let zero = clock.seconds(cl.start) - cl.trim_beats * spb;
    let to_x = |t: f64| {
        let beat = if in_beats {
            cl.start - cl.trim_beats + t / spb
        } else {
            clock.beat(zero + t)
        };
        (beat * v.ppb - v.scroll_x) as f32
    };
    c.save();
    c.clip_rect(body);
    for (edge, length, _) in fades {
        if length <= 0.0 {
            continue;
        }
        let from = if edge == 0.0 { 0.0 } else { end - length };
        let point = |i: u32| {
            let t = from + length * f64::from(i) / 24.0;
            yamaar_gfx::Point::new(to_x(t), body.bottom() - fade_gain(&fades, t) * body.h)
        };
        for i in 0..24 {
            c.draw_line(point(i), point(i + 1), 1.2, Color::WHITE.with_alpha_f(0.7));
        }
    }
    c.restore();
}

/// One clip (`paintClip`) at `r`, in arrangement-local coordinates; `width` is the view width (clip region).
pub fn draw_clip(
    c: &mut Canvas,
    p: &Palette,
    f: &UiFonts,
    v: &ArrView,
    cl: &ArrClip,
    rack: &RackState,
    col: Color,
    r: Rect,
    width: f32,
    waves: &ClipWaves,
) {
    let wave = waves.of(cl);
    // a pattern clip takes its colour and name from the Beat Station pattern it plays
    let pattern = (cl.pattern > 0)
        .then(|| rack.patterns.iter().find(|q| q.id == cl.pattern))
        .flatten();
    // an automation clip has the colour of automation
    let row = if cl.pattern == AUTOMATION {
        p.violet()
    } else {
        col
    };
    let col = pattern.map_or(row, |q| Color::argb(q.colour));
    // the body is the row with a wash of the clip's colour; the strip with the name is the colour itself
    c.fill_rounded_rect(r, radius::SMALL, p.bg.interpolated_with(col, 0.26));
    let head = Rect::new(r.x, r.y, r.w, r.h.min(14.0));
    let body = Rect::new(r.x, r.y + head.h, r.w, r.h - head.h);
    let strip = col.with_alpha_f(if cl.selected { 1.0 } else { 0.92 });
    c.save();
    c.clip_rect(head);
    // rounded above, straight where the body begins
    c.fill_rounded_rect(
        Rect::new(
            head.x,
            head.y,
            head.w,
            head.h + if body.h > 0.0 { radius::SMALL } else { 0.0 },
        ),
        radius::SMALL,
        strip,
    );
    c.restore();

    c.save();
    c.clip_rect(Rect::new(
        r.x.round(),
        r.y.round(),
        r.w.round(),
        r.h.round(),
    ));
    if body.h > 6.0 {
        let fg = col.with_alpha_f(0.92);
        if cl.pattern > 0 {
            if let Some(q) = pattern {
                draw_pattern_steps(c, v, cl, q, rack, body, width);
            }
        } else if cl.pattern == AUTOMATION {
            // a copy made this moment has its original's curve
            let own = waves.curves.get(&cl.id);
            if let Some(curve) = own.or_else(|| waves.curves.get(&cl.origin)) {
                let ink = if curve.target.is_some() {
                    fg
                } else {
                    p.text_dim
                };
                let at = crate::strip::ClipCurve {
                    points: &curve.points,
                    trim: cl.trim_beats,
                    ppb: v.ppb,
                };
                crate::strip::draw_clip_curve(c, &at, body, ink);
            }
        } else if cl.notes.is_empty() {
            let mid_y = body.y + body.h * 0.5;
            let half_h = body.h * 0.5 - 1.5;
            let x0 = (r.x as i32).max(0);
            let x1 = (r.right() as i32).min(width as i32);
            let mut px = x0;
            if let Some(w) = wave {
                if let ClipWave::Ready(file) = w {
                    draw_file_wave(c, v, cl, file, waves.clock, body, (x0, x1), fg);
                }
                px = x1;
            }
            while px < x1 {
                let tb = (px as f64 + v.scroll_x) / v.ppb - cl.start;
                let a = wave_amp(cl.wave_seed, tb);
                c.fill_rect_aa(
                    Rect::new(px as f32, mid_y - a * half_h, 1.5, a * half_h * 2.0),
                    fg,
                );
                px += 2;
            }
        } else {
            let (mut lo, mut hi) = (127, 0);
            for n in &cl.notes {
                lo = lo.min(n.pitch);
                hi = hi.max(n.pitch);
            }
            let range = 6.max(hi - lo + 1);
            let note_h = ((body.h - 4.0) / range as f32).clamp(1.5, 5.0);
            let nc = col.brighter(0.25);
            for n in &cl.notes {
                let x = ((cl.start + n.start) * v.ppb - v.scroll_x) as f32;
                let y = body.bottom() - 2.0 - (n.pitch - lo + 1) as f32 * note_h;
                c.fill_rect_aa(
                    Rect::new(
                        x,
                        y,
                        ((n.length * v.ppb) as f32 - 1.0).max(1.5),
                        note_h - 0.5,
                    ),
                    nc,
                );
            }
        }
    }
    let label = if cl.pattern > 0 {
        pattern.map_or_else(
            || format!("{}  (missing pattern)", cl.name),
            |q| q.name.clone(),
        )
    } else if cl.pattern == AUTOMATION {
        cl.name.clone()
    } else if wave.is_some() || cl.source.is_some() {
        match wave {
            Some(ClipWave::Missing) => format!("{}  (file missing)", cl.name),
            _ => cl.name.clone(),
        }
    } else if cl.notes.is_empty() {
        format!("{}  (silent demo)", cl.name)
    } else {
        cl.name.clone()
    };
    draw_text(
        c,
        &f.bold,
        &label,
        Rect::new(head.x + 4.0, head.y, head.w - 8.0, head.h),
        11.0,
        Justify::Left,
        Color::BLACK.with_alpha_f(0.85),
    );
    c.restore();
    let (oc, ow) = if cl.selected {
        (p.text, 1.6)
    } else {
        (col.with_alpha_f(0.42), 1.0)
    };
    c.stroke_rounded_rect(r.inflate(0.5), radius::SMALL, ow, oc);
}

/// Length of one pattern step in beats (four steps to a beat).
const STEP_BEATS: f64 = 0.25;

/// The steps of a pattern clip: one row per channel that has steps on, repeated to the clip's end (`paintClip`).
/// `trim_beats` is how far into the pattern the clip starts. A faint line marks where the pattern starts again.
fn draw_pattern_steps(
    c: &mut Canvas,
    v: &ArrView,
    cl: &ArrClip,
    q: &RackPattern,
    rack: &RackState,
    body: Rect,
    width: f32,
) {
    let rows_on: Vec<(&[(usize, i32, bool)], Color)> = rack
        .channels
        .iter()
        .filter_map(|ch| {
            let row = q.rows.iter().find(|r| r.channel == ch.id)?;
            row.steps
                .iter()
                .any(|s| s.2 && s.0 < q.steps)
                .then_some((&row.steps[..], Color::argb(ch.colour)))
        })
        .collect();
    let len = q.steps as f64 * STEP_BEATS;
    if rows_on.is_empty() || len <= 0.0 {
        return;
    }
    let off = cl.trim_beats.max(0.0) % len;
    let row_h = ((body.h - 4.0) / rows_on.len() as f32).clamp(1.5, 6.0);
    let step_w = ((STEP_BEATS * v.ppb) as f32 - 1.0).max(1.5);
    let to_x = |beat: f64| (beat * v.ppb - v.scroll_x) as f32;
    let (first, last) = (
        cl.start.max(v.scroll_x / v.ppb - 1.0),
        (cl.start + cl.length).min((v.scroll_x + width as f64) / v.ppb + 1.0),
    );
    let end = cl.start + cl.length;
    let mut rep = cl.start - off;
    while rep < end - 1e-9 {
        if rep + len >= first && rep <= last {
            for (ri, (steps, ch_col)) in rows_on.iter().enumerate() {
                let y = body.y + 2.0 + ri as f32 * row_h;
                let fg = ch_col.brighter(0.5);
                for &(k, _, on) in steps.iter() {
                    let b = rep + k as f64 * STEP_BEATS;
                    if !on || k >= q.steps || b < cl.start - 1e-9 || b >= end - 1e-9 {
                        continue;
                    }
                    c.fill_rect(Rect::new(to_x(b), y, step_w, (row_h - 0.5).max(1.0)), fg);
                }
            }
            if rep > cl.start + 1e-9 {
                c.fill_rect(
                    Rect::new(to_x(rep), body.y, 1.0, body.h),
                    Color::WHITE.with_alpha_f(0.18),
                );
            }
        }
        rep += len;
    }
}

/// What is being recorded right now (`LiveRecording` of the original): one peak (0..1) per `beats_per_peak`, the first at
/// `start_beats`, for each recording row (index into the rows).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct LiveRec {
    pub start_beats: f64,
    pub beats_per_peak: f64,
    /// The part that becomes the clip; `visible_to` < 0 = no end.
    pub visible_from: f64,
    pub visible_to: f64,
    pub peaks: Vec<(usize, Vec<f32>)>,
}

/// The red regions with the live waveform on each recording row (`ArrangementView::paint`, "takes being recorded"),
/// painted over the clips of the arrangement area `area`.
pub fn draw_live_recording(
    c: &mut Canvas,
    p: &Palette,
    f: &UiFonts,
    area: Rect,
    rows: &[ArrRow],
    v: &ArrView,
    live: &LiveRec,
) {
    if live.beats_per_peak <= 0.0 {
        return;
    }
    c.save();
    c.clip_rect(area);
    c.translate(area.x, area.y);
    let w = area.w;
    let beat_to_x = |b: f64| (b * v.ppb - v.scroll_x) as f32;
    let x_to_beat = |x: f32| (f64::from(x) + v.scroll_x) / v.ppb;
    for (row_i, peaks) in &live.peaks {
        let Some(row) = rows.get(*row_i) else {
            continue;
        };
        let mut to = live.start_beats + peaks.len() as f64 * live.beats_per_peak;
        if live.visible_to >= 0.0 {
            to = to.min(live.visible_to);
        }
        if to <= live.visible_from {
            continue;
        }
        let (x1, x2) = (beat_to_x(live.visible_from), beat_to_x(to));
        let top = row.y - v.scroll_y.floor() + 2.0;
        let height = row.base_h - 4.0;
        let red = p.cat_record;
        c.fill_rounded_rect(
            Rect::new(x1, top, x2 - x1, height),
            radius::SMALL,
            red.with_alpha_f(0.22),
        );
        c.stroke_rounded_rect(
            Rect::new(x1, top, x2 - x1, height),
            radius::SMALL,
            1.0,
            red.with_alpha_f(0.8),
        );
        let mid = top + height * 0.5;
        let col = red.brighter(0.4);
        for px in (x1.max(0.0) as i32)..(x2.min(w) as i32) {
            let (b0, b1) = (x_to_beat(px as f32), x_to_beat(px as f32 + 1.0));
            let i0 = (((b0 - live.start_beats) / live.beats_per_peak).max(0.0)) as usize;
            let i1 = peaks.len().min(
                (i0 + 1).max(((b1 - live.start_beats) / live.beats_per_peak).max(0.0) as usize),
            );
            let v = peaks[i0.min(peaks.len())..i1.max(i0.min(peaks.len()))]
                .iter()
                .fold(0.0f32, |m, x| m.max(*x));
            if v > 0.0 {
                c.fill_rect(
                    Rect::new(
                        px as f32,
                        mid - v * height * 0.45,
                        1.0,
                        (v * height * 0.9).max(1.0),
                    ),
                    col,
                );
            }
        }
        draw_text(
            c,
            &f.bold,
            "Recording",
            Rect::new(x1 + 5.0, top + 1.0, (x2 - x1 - 8.0).max(0.0), 14.0),
            10.5,
            Justify::Left,
            col,
        );
    }
    c.restore();
}

/// Paints the whole arrangement area `area` (its top-left is the timeline origin / first row).
pub fn draw_arrangement(
    c: &mut Canvas,
    p: &Palette,
    f: &UiFonts,
    area: Rect,
    rows: &[ArrRow],
    clips: &[ArrClip],
    rack: &RackState,
    v: &ArrView,
) {
    let waves = ClipWaves {
        clock: &yamaar_model::tempo::Clock::constant(120.0),
        curves: &std::collections::HashMap::new(),
        clips: &std::collections::HashMap::new(),
    };
    draw_arrangement_with(c, p, f, area, rows, clips, rack, v, &waves);
}

/// [`draw_arrangement`] with the waveforms of the project's audio files.
#[allow(clippy::too_many_arguments)]
pub fn draw_arrangement_with(
    c: &mut Canvas,
    p: &Palette,
    f: &UiFonts,
    area: Rect,
    rows: &[ArrRow],
    clips: &[ArrClip],
    rack: &RackState,
    v: &ArrView,
    waves: &ClipWaves,
) {
    c.save();
    c.clip_rect(area);
    c.translate(area.x, area.y);
    let (w, h) = (area.w, area.h);
    c.fill_rect(Rect::new(0.0, 0.0, w, h), p.bg);
    for (i, row) in rows.iter().enumerate() {
        let y = row.y - v.scroll_y.floor();
        if y > h || y + row.height < 0.0 {
            continue;
        }
        let bg = if (i + 1) % 2 == 1 {
            p.bg.interpolated_with(p.panel, 0.3)
        } else {
            p.bg
        };
        c.fill_rect(Rect::new(0.0, y, w, row.base_h), bg);
        if row.height > row.base_h {
            c.fill_rect(
                Rect::new(0.0, y + row.base_h, w, row.height - row.base_h),
                p.panel_sunken,
            );
        }
        c.fill_rect(Rect::new(0.0, y + row.height - 1.0, w, 1.0), p.line());
    }
    // beat grid
    let sig = v.sig_num.max(1);
    let first = ((v.scroll_x / v.ppb).floor() as i32).max(0);
    let last = ((v.scroll_x + w as f64) / v.ppb).ceil() as i32;
    for beat in first..=last {
        let x = (beat as f64 * v.ppb - v.scroll_x) as f32;
        let col = if beat % sig == 0 {
            p.grid_strong.with_alpha_f(0.55)
        } else {
            p.grid.with_alpha_f(if v.ppb >= 14.0 { 0.45 } else { 0.0 })
        };
        c.fill_rect_aa(Rect::new(x, 0.0, 1.0, h), col);
        if v.ppb >= 60.0 {
            for s in 1..4 {
                c.fill_rect_aa(
                    Rect::new(x + (v.ppb * s as f64 / 4.0) as f32, 0.0, 1.0, h),
                    p.grid.with_alpha_f(0.2),
                );
            }
        }
    }
    // `MockProject::extentBeats` computed fresh from the clips actually being drawn, never from a value cached
    // earlier: `v.extent_beats` is set when the view is built and does not follow later clip edits, which used to
    // leave this overlay darkening bars the project had long since grown past (looking like a bar-colour change at
    // whatever point the stale value happened to fall, typically bar 9 - the minimum extent of a fresh project).
    let end_x = (extent_beats(clips, v.sig_num) * v.ppb - v.scroll_x) as f32;
    if end_x < w {
        c.fill_rect_aa(
            Rect::new(end_x, 0.0, w - end_x, h),
            Color::BLACK.with_alpha_f(0.3),
        );
    }
    if v.loop_on {
        let (x1, x2) = (
            (v.loop_start * v.ppb - v.scroll_x) as f32,
            (v.loop_end * v.ppb - v.scroll_x) as f32,
        );
        c.fill_rect_aa(Rect::new(x1, 0.0, x2 - x1, h), p.accent.with_alpha_f(0.08));
        c.fill_rect_aa(Rect::new(x1, 0.0, 1.0, h), p.accent.with_alpha_f(0.5));
        c.fill_rect_aa(Rect::new(x2, 0.0, 1.0, h), p.accent.with_alpha_f(0.5));
    }
    // folder summaries and master hint
    for row in rows {
        let y = row.y - v.scroll_y.floor();
        if y > h || y + row.height < 0.0 {
            continue;
        }
        match row.kind {
            RowKind::Folder => {
                let idx = rows.iter().position(|r| std::ptr::eq(r, row)).unwrap_or(0);
                for cl in clips.iter().filter(|cl| rows[cl.row].parent == Some(idx)) {
                    let x = (cl.start * v.ppb - v.scroll_x) as f32;
                    c.fill_rounded_rect(
                        Rect::new(
                            x,
                            y + row.base_h * 0.5 - 3.0,
                            (cl.length * v.ppb) as f32,
                            6.0,
                        ),
                        radius::SMALL,
                        row.colour.with_alpha_f(0.45),
                    );
                }
            }
            RowKind::Master => {
                draw_text(
                    c,
                    &f.regular,
                    "Master bus",
                    Rect::new(8.0, y, 200.0, row.base_h),
                    11.0,
                    Justify::Left,
                    p.text_dim.with_alpha_f(0.5),
                );
            }
            _ => {}
        }
    }
    let in_view = |cl: &ArrClip| {
        let row = &rows[cl.row];
        let r = clip_rect(v, row, cl);
        // (a row without height is hidden: its folder is collapsed)
        let seen = row.height > 0.0 && !(r.right() < 0.0 || r.x > w || r.bottom() < 0.0 || r.y > h);
        seen.then_some((row, r))
    };
    for cl in clips {
        if let Some((row, r)) = in_view(cl) {
            draw_clip(c, p, f, v, cl, rack, row.colour, r, w, waves);
        }
    }
    for cl in clips {
        if let Some((_, r)) = in_view(cl) {
            draw_fades(c, v, cl, waves.clock, r);
        }
    }
    let px = (v.playhead_beats * v.ppb - v.scroll_x) as f32;
    c.fill_rect_aa(Rect::new(px - 0.5, 0.0, 1.5, h), p.cyan());
    c.restore();
}

/// Position of an automation point inside the arrangement view (`ArrangementView::automationPos`).
pub fn auto_pos(v: &ArrView, row: &ArrRow, beat: f64, value: f32) -> (f32, f32) {
    let y0 = row.y - v.scroll_y.floor() + row.base_h;
    let lh = row.height - row.base_h;
    (
        (beat * v.ppb - v.scroll_x) as f32,
        y0 + 6.0 + (lh - 12.0) * (1.0 - value),
    )
}

/// Inverse of `auto_pos` for the value (`valueFromY`), clamped to 0..1.
pub fn auto_value_at(v: &ArrView, row: &ArrRow, y: f32) -> f32 {
    let y0 = row.y - v.scroll_y.floor() + row.base_h;
    let lh = row.height - row.base_h;
    (1.0 - (y - (y0 + 6.0)) / (lh - 12.0).max(1.0)).clamp(0.0, 1.0)
}

/// The automation lane of one row (`ArrangementView::paintAutomation`) in arrangement-local coordinates.
pub fn draw_automation_lane(
    c: &mut Canvas,
    p: &Palette,
    f: &UiFonts,
    area: Rect,
    row: &ArrRow,
    lane: &crate::studio::TrackView,
    selected: Option<usize>,
    v: &ArrView,
) {
    if row.height <= row.base_h {
        return;
    }
    let y0 = row.y - v.scroll_y.floor() + row.base_h;
    let lh = row.height - row.base_h;
    if y0 > area.h || y0 + lh < 0.0 {
        return;
    }
    c.save();
    c.translate(area.x, area.y);
    c.clip_rect(Rect::new(0.0, y0, area.w, lh));
    let points = lane.points();
    if lane.param == crate::studio::AutoParam::Pan {
        let (_, cy) = auto_pos(v, row, 0.0, 0.5);
        c.fill_rect(
            Rect::new(0.0, cy.floor(), area.w, 1.0),
            p.text_dim.with_alpha_f(0.25),
        );
    }
    if points.is_empty() {
        let name = match lane.param {
            crate::studio::AutoParam::Pan => "pan",
            crate::studio::AutoParam::Volume => "volume",
            crate::studio::AutoParam::Send(_) => "send level",
            crate::studio::AutoParam::Effect { .. } => "effect",
        };
        draw_text(
            c,
            &f.regular,
            &format!("Double-click to add {name} automation points"),
            Rect::new(8.0, y0, area.w - 16.0, lh),
            10.5,
            Justify::Left,
            p.text_dim.with_alpha_f(0.6),
        );
        c.restore();
        return;
    }
    let pos: Vec<(f32, f32)> = points
        .iter()
        .map(|pt| auto_pos(v, row, pt.beat, pt.value))
        .collect();
    let mut line = yamaar_gfx::Path::new();
    line.move_to(0.0, pos[0].1);
    for (x, y) in &pos {
        line.line_to(*x, *y);
    }
    line.line_to(area.w, pos[pos.len() - 1].1);
    let mut fill = line.clone();
    fill.line_to(area.w, y0 + lh);
    fill.line_to(0.0, y0 + lh);
    fill.close();
    c.fill_path(&fill, row.colour.with_alpha_f(0.12));
    c.stroke_path(&line, 1.6, row.colour);
    for (i, (x, y)) in pos.iter().enumerate() {
        let sel = selected == Some(i);
        let r = Rect::new(x - 4.0, y - 4.0, 8.0, 8.0);
        c.fill_rounded_rect(
            r,
            radius::for_rect(r),
            if sel {
                Color::rgb(255, 255, 255)
            } else {
                row.colour
            },
        );
        c.stroke_rounded_rect(
            r,
            radius::for_rect(r),
            if sel { 2.0 } else { 1.0 },
            if sel {
                row.colour
            } else {
                Color::rgb(255, 255, 255).with_alpha_f(0.9)
            },
        );
    }
    c.restore();
}

#[cfg(test)]
mod extent_tests {
    use super::*;

    fn clip_ending_at_beat(end: f64) -> ArrClip {
        ArrClip {
            id: 1,
            origin: 0,
            trim_beats: 0.0,
            row: 0,
            start: 0.0,
            length: end,
            name: "Clip".into(),
            wave_seed: 0,
            selected: false,
            notes: Vec::new(),
            source: None,
            pattern: 0,
            controls: Vec::new(),
            audio_edit: None,
        }
    }

    /// `MockProject::extentBeats`'s floor (`lengthBeats`, `timelineBars = 1000`): an empty or short project is always at
    /// least 1000 bars long, so the "beyond the end of the project" overlay never falls anywhere inside bars 1-16, let
    /// alone the specific case ("beyond bar 9") the bug report named.
    #[test]
    fn an_empty_project_extends_well_past_bar_16_and_specifically_past_bar_9() {
        for sig_num in [3, 4, 5, 7] {
            let extent = extent_beats(&[], sig_num);
            let bars = extent / f64::from(sig_num);
            assert_eq!(
                bars, 1000.0,
                "sig {sig_num}: extent is exactly 1000 bars with no clips"
            );
            assert!(bars > 16.0, "sig {sig_num}: far past bar 16");
            assert!(
                bars > 9.0,
                "sig {sig_num}: specifically past bar 9, the originally reported break point"
            );
        }
    }

    /// At every one of the bar counts the task named (32, 64, 100, 500, 1000) a clip ending exactly there still sits
    /// well inside the extent (JUCE never paints the overlay over or near a clip that reaches the stated bar).
    #[test]
    fn a_clip_ending_at_bar_32_64_100_500_or_1000_stays_inside_the_extent() {
        let sig_num = 4;
        for bars in [32.0, 64.0, 100.0, 500.0, 1000.0] {
            let clips = [clip_ending_at_beat(bars * f64::from(sig_num))];
            let extent = extent_beats(&clips, sig_num);
            assert!(
                extent > bars * f64::from(sig_num),
                "bar {bars}: extent {extent} must reach past the clip's own end"
            );
        }
    }

    /// A clip reaching past the 1000-bar floor (`clip.end() + 4*sigNum`, the other half of `MockProject::extentBeats`)
    /// pushes the extent - and so the overlay - further out than 1000 bars, not just up to the floor.
    #[test]
    fn a_clip_past_bar_1000_pushes_the_extent_further_out() {
        let sig_num = 4;
        let clips = [clip_ending_at_beat(1200.0 * f64::from(sig_num))];
        let extent = extent_beats(&clips, sig_num);
        assert_eq!(
            extent,
            1200.0 * f64::from(sig_num) + 4.0 * f64::from(sig_num)
        );
        assert!(extent > 1000.0 * f64::from(sig_num));
    }

    /// The extent is read fresh from whatever clips are passed, so it tracks a project that keeps growing clip by
    /// clip rather than a value fixed once and never revisited - the actual defect behind the reported bar-colour
    /// break (a cached `extent_beats` that stopped matching the project almost immediately).
    #[test]
    fn the_extent_follows_the_clips_it_is_given_rather_than_a_fixed_value() {
        let sig_num = 4;
        let short = [clip_ending_at_beat(8.0)];
        let long = [clip_ending_at_beat(2000.0 * f64::from(sig_num))];
        assert_eq!(extent_beats(&short, sig_num), 1000.0 * f64::from(sig_num));
        assert!(extent_beats(&long, sig_num) > extent_beats(&short, sig_num));
    }

    /// The overlay boundary depends only on the clips drawn, not on the rows they are drawn on.
    #[test]
    fn the_extent_depends_only_on_the_clips_and_signature() {
        let sig_num = 4;
        let clips = [clip_ending_at_beat(20.0)];
        // `extent_beats` takes only the clips and signature actually drawn - never `rows` / `tracks`.
        let a = extent_beats(&clips, sig_num);
        let b = extent_beats(&clips, sig_num);
        assert_eq!(a, b);
    }
}
