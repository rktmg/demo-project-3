//! Non-destructive audio-clip edit (`audioEdit` object in the project file): segments → reverse → gain → fades.
//! Parsed from the clip's `raw` object so every key stays preserved by the project layer.
//! Tempo sync, warp markers and pitch shift follow `Engine/AudioEdit.cpp` of the JUCE v12 tree (WSOLA time-stretch, warp
//! map, cubic resampling for the pitch); see `tests/warp_reference.rs` for the comparison with that code's own output.
//! NOT implemented (reported by [`ClipEdit::unsupported`]): the Rust-only `stretchRatio` key (the JUCE tree has none).
//! Order and formulas follow the documented behaviour: gain = 10^(dB/20) with dB clamped to −60..+24; fade lengths are
//! rounded to frames and limited to the clip length; fade-in is applied from the start, fade-out to the end.

use yamaar_core::{Obj, Value};
use yamaar_dsp::resample::fade_shape;
use yamaar_media::AudioBuffer;

#[derive(Clone, Debug, PartialEq)]
pub struct ClipEdit {
    pub segments: Vec<(f64, f64)>,
    pub reverse: bool,
    pub tempo_sync: bool,
    pub source_bpm: f64,
    /// (assembled seconds, beat) pairs; see [`ClipEdit::sanitize_markers`].
    pub warp_markers: Vec<(f64, f64)>,
    pub downbeat_seconds: f64,
    pub pitch_semitones: f64,
    pub stretch_ratio: f64,
    pub gain_db: f64,
    pub fade_in_seconds: f64,
    pub fade_out_seconds: f64,
    pub fade_in_curve: f64,
    pub fade_out_curve: f64,
    /// ME-4, opt-in: a pitch shift up (the stretched audio played faster) goes through the low-pass resampler instead of
    /// the plain cubic, so it does not alias. Off by default and absent from JUCE projects: the cubic is what JUCE plays
    /// (`warp_reference.rs` pins it). Stored as `audioEdit.antiAliasPitch` only when it was set.
    pub anti_alias_pitch: bool,
}

fn num(o: &Obj, k: &str, d: f64) -> f64 {
    o.get(k).map_or(d, |v| v.f64_or(d))
}

impl ClipEdit {
    /// `None` when the clip has no `audioEdit` object.
    pub fn from_clip_raw(raw: &Obj) -> Option<ClipEdit> {
        let e = raw.get("audioEdit")?.as_obj()?;
        let segments = e
            .get("segments")
            .and_then(Value::as_arr)
            .map(|a| {
                a.iter()
                    .filter_map(Value::as_obj)
                    .map(|s| (num(s, "start", 0.0), num(s, "end", 0.0)))
                    .collect()
            })
            .unwrap_or_default();
        Some(ClipEdit {
            segments,
            reverse: e.get("reverse").is_some_and(|v| v.bool_or(false)),
            tempo_sync: e.get("tempoSync").is_some_and(|v| v.bool_or(false)),
            source_bpm: num(e, "sourceBpm", 0.0),
            warp_markers: e
                .get("warpMarkers")
                .and_then(Value::as_arr)
                .map(|a| {
                    a.iter()
                        .filter_map(Value::as_obj)
                        .map(|m| (num(m, "sourceSeconds", 0.0), num(m, "beat", 0.0)))
                        .collect()
                })
                .unwrap_or_default(),
            downbeat_seconds: num(e, "downbeatSeconds", 0.0),
            pitch_semitones: num(e, "pitchSemitones", 0.0),
            stretch_ratio: num(e, "stretchRatio", 1.0),
            gain_db: num(e, "gainDb", 0.0),
            fade_in_seconds: num(e, "fadeInSeconds", 0.0),
            fade_out_seconds: num(e, "fadeOutSeconds", 0.0),
            fade_in_curve: num(e, "fadeInCurve", 0.0),
            fade_out_curve: num(e, "fadeOutCurve", 0.0),
            anti_alias_pitch: e.get("antiAliasPitch").is_some_and(|v| v.bool_or(false)),
        })
    }

    /// The edit a clip of an older project stands for when it has the plain `reversed` flag and no `audioEdit`: the whole
    /// file, played backwards.
    pub fn legacy_reverse() -> ClipEdit {
        ClipEdit {
            segments: vec![(0.0, 1.0e9)],
            reverse: true,
            tempo_sync: false,
            source_bpm: 0.0,
            warp_markers: Vec::new(),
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

    /// Features stored in the file that this build does not apply.
    pub fn unsupported(&self) -> Vec<&'static str> {
        let mut v = Vec::new();
        if (self.stretch_ratio - 1.0).abs() > 1e-9 {
            v.push("time stretch");
        }
        v
    }

    /// Length of the clip's segments played one after another (seconds).
    pub fn assembled_length(&self) -> f64 {
        self.segments
            .iter()
            .map(|&(a, b)| if b > a { b - a } else { 0.0 })
            .sum()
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

    /// Markers sorted, finite, strictly increasing in both coordinates and inside the clip (one may sit at the end).
    pub fn sanitize_markers(&self) -> Vec<(f64, f64)> {
        let mut m = self.warp_markers.clone();
        m.sort_by(|a, b| a.0.partial_cmp(&b.0).unwrap_or(std::cmp::Ordering::Equal));
        let len = self.assembled_length();
        let (mut last_src, mut last_beat) = (0.0f64, 0.0f64);
        let mut kept = Vec::new();
        for (s, b) in m {
            if !s.is_finite() || !b.is_finite() {
                continue;
            }
            if s <= last_src + 1e-4 || s > len + 1e-9 || b <= last_beat + 1e-4 {
                continue;
            }
            kept.push((s, b));
            last_src = s;
            last_beat = b;
        }
        kept
    }

    /// Warp map: beat at an assembled second (source tempo after the last marker; also without tempo sync).
    pub fn beat_at_assembled(&self, markers: &[(f64, f64)], r: f64) -> f64 {
        let (mut src, mut beat) = (0.0f64, 0.0f64);
        for &(ms, mb) in markers {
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
    pub fn assembled_at_beat(&self, markers: &[(f64, f64)], b: f64) -> f64 {
        let (mut src, mut beat) = (0.0f64, 0.0f64);
        for &(ms, mb) in markers {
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

    /// Seconds the clip plays at `bpm` for assembled second `r`.
    pub fn output_at(&self, markers: &[(f64, f64)], r: f64, bpm: f64) -> f64 {
        if !self.warp_active() || bpm <= 0.0 || bpm.is_nan() {
            return r;
        }
        self.beat_at_assembled(markers, r) * 60.0 / bpm
    }

    /// Assembled second that plays at output second `t`.
    pub fn assembled_at(&self, markers: &[(f64, f64)], t: f64, bpm: f64) -> f64 {
        if !self.warp_active() || bpm <= 0.0 || bpm.is_nan() {
            return t;
        }
        self.assembled_at_beat(markers, t * bpm / 60.0)
    }

    /// Length of the clip's audio after tempo sync at project tempo `bpm` (seconds).
    pub fn output_length(&self, bpm: f64) -> f64 {
        let m = self.sanitize_markers();
        self.output_at(&m, self.assembled_length(), bpm)
    }

    /// Render the edited audio at the file's own sample rate. `None` = nothing to play (no usable segment).
    pub fn apply(&self, file: &AudioBuffer, project_bpm: f64) -> Option<AudioBuffer> {
        let bad = project_bpm <= 0.0 || project_bpm.is_nan();
        let bpm = if bad { 120.0 } else { project_bpm };
        self.apply_timed(file, &|b| b * 60.0 / bpm, &|t| t * bpm / 60.0)
    }

    /// Like [`ClipEdit::apply`] in a song whose tempo changes: `seconds` says when a beat of the clip sounds, counted from its
    /// first one, and `beats` is the inverse. Only a clip that follows the tempo asks.
    pub fn apply_timed(
        &self,
        file: &AudioBuffer,
        seconds: &dyn Fn(f64) -> f64,
        beats: &dyn Fn(f64) -> f64,
    ) -> Option<AudioBuffer> {
        let rate = file.sample_rate as f64;
        if rate <= 0.0 || file.channels.is_empty() {
            return None;
        }
        let total = file.frames() as i64;
        let mut out: Vec<Vec<f32>> = vec![Vec::new(); file.channels.len()];
        for &(s, e) in &self.segments {
            let a = ((s * rate).round() as i64).clamp(0, total);
            let b = ((e * rate).round() as i64).clamp(a, total);
            for (c, ch) in file.channels.iter().enumerate() {
                out[c].extend_from_slice(&ch[a as usize..b as usize]);
            }
        }
        let n = out[0].len();
        if n == 0 {
            return None;
        }
        if self.reverse {
            out.iter_mut().for_each(|c| c.reverse());
        }
        let mut n = n;
        let factor = pitch_factor(self.pitch_semitones);
        let pitched = (factor - 1.0).abs() > 1e-6;
        if self.warp_active() || pitched {
            let markers = self.sanitize_markers();
            let warp = self.warp_active();
            let mut out_seconds = self.assembled_length();
            if warp {
                out_seconds = seconds(self.beat_at_assembled(&markers, out_seconds));
            }
            let stretched = ((out_seconds * rate * factor).round() as i64).max(1) as usize;
            let mut p = time_stretch(&out, rate, stretched, |o| {
                let t = o / (rate * factor);
                rate * if warp {
                    self.assembled_at_beat(&markers, beats(t))
                } else {
                    t
                }
            });
            if pitched {
                // play the stretched audio faster / slower: the length comes back, the pitch moves
                for ch in p.iter_mut() {
                    *ch = if self.anti_alias_pitch {
                        yamaar_dsp::resample::resample_playback(ch, rate * factor, rate)
                    } else {
                        yamaar_dsp::resample::resample_cubic(ch, rate * factor, rate)
                    };
                }
            }
            out = p;
            n = out[0].len();
            if n == 0 {
                return None;
            }
        }
        let gain_db = if self.gain_db.is_finite() {
            self.gain_db.clamp(-60.0, 24.0)
        } else {
            0.0
        };
        let gain = 10f64.powf(gain_db / 20.0) as f32;
        let fade_in = (((self.fade_in_seconds.max(0.0)) * rate).round() as i64).min(n as i64);
        let fade_out = (((self.fade_out_seconds.max(0.0)) * rate).round() as i64).min(n as i64);
        for ch in out.iter_mut() {
            ch.iter_mut().for_each(|s| *s *= gain);
            for i in 0..fade_in {
                ch[i as usize] *= fade_shape(i as f64 / fade_in as f64, self.fade_in_curve);
            }
            for i in 0..fade_out {
                ch[n - 1 - i as usize] *=
                    fade_shape(i as f64 / fade_out as f64, self.fade_out_curve);
            }
        }
        Some(AudioBuffer {
            sample_rate: file.sample_rate,
            channels: out,
        })
    }
}

/// 2^(semitones/12) with the semitones limited to -24..24.
pub fn pitch_factor(semitones: f64) -> f64 {
    let s = if semitones.is_finite() {
        semitones.clamp(-24.0, 24.0)
    } else {
        0.0
    };
    2f64.powf(s / 12.0)
}

/// WSOLA time-stretch (pitch kept), the algorithm of `timeStretch` in the JUCE v12 `AudioEdit.cpp`: frames of about 46 ms
/// with 50 % overlap (Hann windows), each taken from near the position `input_frame_at` asks for and moved by up to about
/// 10 ms to the best normalised cross-correlation with the natural continuation of the previous frame (coarse, then fine).
pub fn time_stretch(
    input: &[Vec<f32>],
    sample_rate: f64,
    out_frames: usize,
    input_frame_at: impl Fn(f64) -> f64,
) -> Vec<Vec<f32>> {
    let channels = input.len();
    let mut out: Vec<Vec<f32>> = vec![Vec::new(); channels];
    if channels == 0 || out_frames == 0 {
        return out;
    }
    let in_frames = input[0].len() as i64;
    for ch in out.iter_mut() {
        *ch = vec![0.0; out_frames];
    }
    if in_frames <= 0 {
        return out;
    }
    let frame = 64.max(((sample_rate * 0.046).round() as i64 & !1) as usize) as i64;
    let hop = frame / 2;
    let tolerance = 8.max((sample_rate * 0.010).round() as i64);
    let window: Vec<f32> = (0..frame)
        .map(|i| (0.5 - 0.5 * (2.0 * std::f64::consts::PI * i as f64 / frame as f64).cos()) as f32)
        .collect();
    let mut mono = vec![0.0f32; in_frames as usize];
    for ch in input {
        for (m, s) in mono.iter_mut().zip(ch) {
            *m += *s / channels as f32;
        }
    }
    let at = |i: i64| -> f32 {
        if i >= 0 && i < in_frames {
            mono[i as usize]
        } else {
            0.0
        }
    };
    let similarity = |cand: i64, natural: i64, stride: usize| -> f64 {
        let (mut dot, mut energy) = (0.0f64, 1.0e-9f64);
        let mut i = 0i64;
        while i < hop {
            let c = at(cand + i);
            dot += c as f64 * at(natural + i) as f64;
            energy += c as f64 * c as f64;
            i += stride as i64;
        }
        dot / energy.sqrt()
    };
    let out_n = out_frames as i64;
    let mut previous = 0i64;
    let mut first = true;
    let mut o = -hop;
    while o < out_n {
        let mapped = input_frame_at((o + hop).max(0) as f64);
        let nominal = (if mapped.is_finite() { mapped } else { 0.0 }).round() as i64 - hop;
        let mut best = nominal;
        if !first {
            let natural = previous + hop;
            let mut best_score = -1.0e300f64;
            let mut d = -tolerance;
            while d <= tolerance {
                let sc = similarity(nominal + d, natural, 4);
                if sc > best_score {
                    best_score = sc;
                    best = nominal + d;
                }
                d += 4;
            }
            let coarse = best;
            for d in -3..=3 {
                let sc = similarity(coarse + d, natural, 2);
                if sc > best_score {
                    best_score = sc;
                    best = coarse + d;
                }
            }
        }
        first = false;
        previous = best;
        for (src, dst) in input.iter().zip(out.iter_mut()) {
            for i in 0..frame {
                let (w, r) = (o + i, best + i);
                if w < 0 || w >= out_n || r < 0 || r >= in_frames {
                    continue;
                }
                dst[w as usize] += src[r as usize] * window[i as usize];
            }
        }
        o += hop;
    }
    out
}

/// Result of [`detect_tempo`].
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct TempoEstimate {
    pub ok: bool,
    pub bpm: f64,
    /// The strongest beat phase: the first beat at or after the start.
    pub first_beat_seconds: f64,
    /// Above 1.5 is a clear pulse.
    pub confidence: f64,
}

/// Tempo of an audio buffer (`detectTempo` of the JUCE v12 `AudioEdit.cpp`): onset strength (rise of the log energy of the
/// first difference, 5 ms hops), then the beat period with the best comb fit over the whole file, preferring tempi near
/// 120 BPM a little, a half / double check, refined to 0.01 BPM. Needs at least 3 s of audio.
pub fn detect_tempo(a: &AudioBuffer, min_bpm: f64, max_bpm: f64) -> TempoEstimate {
    let mut result = TempoEstimate::default();
    let rate = a.sample_rate as f64;
    let total = a.frames() as i64;
    if rate <= 0.0 || a.channels.is_empty() || total < (rate * 3.0) as i64 {
        return result;
    }
    let min_bpm = min_bpm.clamp(20.0, 300.0);
    let max_bpm = max_bpm.clamp(min_bpm + 1.0, 300.0);
    let hop = 16.max((rate * 0.005).round() as i64);
    let hop_seconds = hop as f64 / rate;
    let frames = total / hop;
    let mut env = vec![0.0f64; frames as usize];
    let mut prev = 0.0f32;
    for f in 0..frames {
        let mut energy = 0.0f64;
        for i in 0..hop {
            let idx = (f * hop + i) as usize;
            let mut s = 0.0f32;
            for ch in &a.channels {
                s += ch[idx];
            }
            let d = s - prev;
            prev = s;
            energy += d as f64 * d as f64;
        }
        env[f as usize] = (1000.0 * energy / hop as f64).ln_1p();
    }
    let mut onset = vec![0.0f64; frames as usize];
    let mut mean = 0.0f64;
    for f in 1..frames as usize {
        onset[f] = (env[f] - env[f - 1]).max(0.0);
        mean += onset[f];
    }
    mean /= frames.max(1) as f64;
    if mean <= 1.0e-12 {
        return result;
    }
    let value_at = |pos: f64| -> f64 {
        if pos < 0.0 {
            return 0.0;
        }
        let i = pos as i64;
        if i + 1 >= frames {
            return 0.0;
        }
        let t = pos - i as f64;
        onset[i as usize] * (1.0 - t) + onset[i as usize + 1] * t
    };
    let comb = |period: f64, best_phase: &mut f64| -> f64 {
        let mut best = -1.0f64;
        let phases = 1.max(period.ceil() as i64);
        for p in 0..phases {
            let (mut sum, mut count) = (0.0f64, 0i64);
            let mut pos = p as f64;
            while pos < frames as f64 {
                sum += value_at(pos);
                count += 1;
                pos += period;
            }
            let avg = if count > 0 { sum / count as f64 } else { 0.0 };
            if avg > best {
                best = avg;
                *best_phase = p as f64;
            }
        }
        best
    };
    let prior = |bpm: f64| {
        let o = (bpm / 120.0).log2();
        (-0.5 * o * o / (0.9 * 0.9)).exp()
    };
    let (mut best_bpm, mut best_score, mut best_phase) = (0.0f64, -1.0f64, 0.0f64);
    let mut bpm = min_bpm;
    while bpm <= max_bpm {
        let mut phase = 0.0;
        let s = comb(60.0 / bpm / hop_seconds, &mut phase) * prior(bpm);
        if s > best_score {
            best_score = s;
            best_bpm = bpm;
            best_phase = phase;
        }
        bpm += 0.5;
    }
    if best_bpm * 2.0 <= max_bpm {
        let (mut p1, mut p2) = (0.0, 0.0);
        let slow = comb(60.0 / best_bpm / hop_seconds, &mut p1);
        let fast = comb(60.0 / (best_bpm * 2.0) / hop_seconds, &mut p2);
        if fast >= 0.85 * slow {
            best_bpm *= 2.0;
            best_phase = p2;
        }
    }
    let (mut fine_bpm, mut fine_score) = (best_bpm, -1.0f64);
    let mut bpm = best_bpm - 0.6;
    while bpm <= best_bpm + 0.6 {
        let mut phase = 0.0;
        let s = comb(60.0 / bpm / hop_seconds, &mut phase);
        if s > fine_score {
            fine_score = s;
            fine_bpm = bpm;
            best_phase = phase;
        }
        bpm += 0.01;
    }
    result.ok = true;
    result.bpm = (fine_bpm * 100.0).round() / 100.0;
    if (result.bpm - result.bpm.round()).abs() < 0.06 {
        result.bpm = result.bpm.round();
    }
    result.first_beat_seconds = best_phase * hop_seconds;
    result.confidence = fine_score / mean;
    result
}

fn put(o: &mut Obj, k: &str, v: f64) {
    o.set(k, Value::Num(v));
}

impl ClipEdit {
    /// Writes this edit as the clip's `audioEdit` object. Keys of an existing object that this type does not know are kept.
    pub fn write_to_clip_raw(&self, raw: &mut Obj) {
        let mut e = raw
            .get("audioEdit")
            .and_then(Value::as_obj)
            .cloned()
            .unwrap_or_default();
        let segs = self
            .segments
            .iter()
            .map(|&(a, b)| {
                let mut s = Obj::new();
                put(&mut s, "start", a);
                put(&mut s, "end", b);
                Value::Obj(s)
            })
            .collect();
        e.set("segments", Value::Arr(segs));
        e.set("reverse", Value::Bool(self.reverse));
        e.set("tempoSync", Value::Bool(self.tempo_sync));
        put(&mut e, "sourceBpm", self.source_bpm);
        let marks = self
            .warp_markers
            .iter()
            .map(|&(s, b)| {
                let mut m = Obj::new();
                put(&mut m, "sourceSeconds", s);
                put(&mut m, "beat", b);
                Value::Obj(m)
            })
            .collect();
        e.set("warpMarkers", Value::Arr(marks));
        put(&mut e, "downbeatSeconds", self.downbeat_seconds);
        put(&mut e, "pitchSemitones", self.pitch_semitones);
        if (self.stretch_ratio - 1.0).abs() > 1e-9 || e.get("stretchRatio").is_some() {
            put(&mut e, "stretchRatio", self.stretch_ratio);
        }
        put(&mut e, "gainDb", self.gain_db);
        put(&mut e, "fadeInSeconds", self.fade_in_seconds);
        put(&mut e, "fadeOutSeconds", self.fade_out_seconds);
        put(&mut e, "fadeInCurve", self.fade_in_curve);
        put(&mut e, "fadeOutCurve", self.fade_out_curve);
        if self.anti_alias_pitch || e.get("antiAliasPitch").is_some() {
            e.set("antiAliasPitch", Value::Bool(self.anti_alias_pitch));
        }
        raw.set("audioEdit", Value::Obj(e));
    }
}
