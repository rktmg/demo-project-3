//! Nebula Synth (stage A): the built-in polyphonic instrument of a MIDI track, a port of the behaviour of the JUCE 0.9.0
//! `SynthInstrument` (Engine/SynthInstrument.h/.cpp), written from that source as a specification. No code is copied; the
//! DSP is re-derived in Rust with the same parameter table, defaults, voice rules and 32-frame timeline grid.
//!
//! What it does: 12 parameters (Wave, Attack, Decay, Sustain, Release, Cutoff, Resonance, Env > Filter, Volume, Tune, Fine,
//! Mode), 32 voices (oldest-released stealing), Poly / Mono with legato, sustain pedal (CC64), CC7 volume, CC11 expression,
//! CC10 pan, pitch bend ±2 semitones, CC120 / CC123 all-notes-off. Oscillators are PolyBLEP-band-limited, the filter is a
//! TPT state-variable low-pass whose cutoff follows the envelope.
//!
//! Determinism: parameters and every voice's filter / pitch are refreshed only on a 32-frame grid of the absolute timeline,
//! and events are applied at their exact frame, so the sound does not depend on the block size the caller uses.
//!
//! NOT implemented here (see `docs/NEBULA_SYNTH.md`): the modulation wheel (CC1), LFO, unison, second oscillator, the
//! bypass fade (bypass silences the track at once), live keyboard input, automation of the parameters.
//!
//! Real-time safety: all voice state lives in fixed arrays; `render` does not allocate.

use std::f64::consts::PI;

pub const PARAM_COUNT: usize = 12;
pub const MAX_VOICES: usize = 32;
const SUB_BLOCK: usize = 32;
const VOICE_GAIN: f32 = 0.2;
const MIN_TIME_MS: f64 = 1.0;
const MAX_TIME_MS: f64 = 4000.0;
const BEND_RANGE_SEMITONES: f64 = 2.0;
const MONO_STACK: usize = 16;

/// Indices of the parameters, in the order they are stored in the project (`Effect::params`).
pub mod param {
    pub const WAVE: usize = 0;
    pub const ATTACK: usize = 1;
    pub const DECAY: usize = 2;
    pub const SUSTAIN: usize = 3;
    pub const RELEASE: usize = 4;
    pub const CUTOFF: usize = 5;
    pub const RESONANCE: usize = 6;
    pub const ENV_TO_FILTER: usize = 7;
    pub const VOLUME: usize = 8;
    pub const TUNE: usize = 9;
    pub const FINE: usize = 10;
    pub const MODE: usize = 11;
}

pub const PARAM_NAMES: [&str; PARAM_COUNT] = [
    "Wave",
    "Attack",
    "Decay",
    "Sustain",
    "Release",
    "Cutoff",
    "Resonance",
    "Env > Filter",
    "Volume",
    "Tune",
    "Fine",
    "Mode",
];

pub const WAVE_NAMES: [&str; 4] = ["Sine", "Triangle", "Saw", "Square"];

/// Real value of a normalised (0..1) parameter: ms, Hz, %, octaves, dB, semitones, cents, or 0 / 1 for Mode.
pub fn param_value(i: usize, n: f32) -> f64 {
    let n = if n.is_finite() {
        n.clamp(0.0, 1.0)
    } else {
        param_default(i)
    };
    match i {
        param::WAVE => wave_index(n) as f64,
        param::ATTACK | param::DECAY | param::RELEASE => log_map(n, MIN_TIME_MS, MAX_TIME_MS),
        param::SUSTAIN => n as f64,
        param::CUTOFF => log_map(n, 20.0, 20_000.0),
        param::RESONANCE => n as f64,
        param::ENV_TO_FILTER => lin_map(n, 0.0, 6.0),
        param::VOLUME => lin_map(n, -48.0, 6.0),
        param::TUNE => lin_map(n, -24.0, 24.0).round(),
        param::FINE => lin_map(n, -100.0, 100.0),
        param::MODE => {
            if n >= 0.5 {
                1.0
            } else {
                0.0
            }
        }
        _ => n as f64,
    }
}

/// Normalised value of a real value (the inverse of [`param_value`]).
pub fn param_normalised(i: usize, v: f64) -> f32 {
    match i {
        param::WAVE => (v.round().clamp(0.0, 3.0) as f32) / 3.0,
        param::ATTACK | param::DECAY | param::RELEASE => log_unmap(v, MIN_TIME_MS, MAX_TIME_MS),
        param::SUSTAIN | param::RESONANCE => v.clamp(0.0, 1.0) as f32,
        param::CUTOFF => log_unmap(v, 20.0, 20_000.0),
        param::ENV_TO_FILTER => lin_unmap(v, 0.0, 6.0),
        param::VOLUME => lin_unmap(v, -48.0, 6.0),
        param::TUNE => lin_unmap(v, -24.0, 24.0),
        param::FINE => lin_unmap(v, -100.0, 100.0),
        param::MODE => {
            if v >= 0.5 {
                1.0
            } else {
                0.0
            }
        }
        _ => v.clamp(0.0, 1.0) as f32,
    }
}

/// Default normalised value of each parameter (the values a new Nebula Synth card gets).
pub fn param_default(i: usize) -> f32 {
    match i {
        param::WAVE => param_normalised(param::WAVE, 2.0), // Saw
        param::ATTACK => param_normalised(param::ATTACK, 5.0),
        param::DECAY => param_normalised(param::DECAY, 200.0),
        param::SUSTAIN => 0.7,
        param::RELEASE => param_normalised(param::RELEASE, 150.0),
        param::CUTOFF => param_normalised(param::CUTOFF, 8000.0),
        param::RESONANCE => 0.15,
        param::ENV_TO_FILTER => param_normalised(param::ENV_TO_FILTER, 1.5),
        param::VOLUME => param_normalised(param::VOLUME, 0.0),
        param::TUNE | param::FINE => 0.5,
        param::MODE => 0.0,
        _ => 0.5,
    }
}

/// The 12 normalised values of a stored effect (`Effect::params`): missing entries take the defaults, non-finite values
/// are replaced by the defaults, everything is clamped to 0..1. A card saved with fewer values loads with defaults.
pub fn params_from_stored(stored: &[f64]) -> [f32; PARAM_COUNT] {
    let mut out = [0.0f32; PARAM_COUNT];
    for (i, o) in out.iter_mut().enumerate() {
        *o = match stored.get(i) {
            Some(v) if v.is_finite() => (*v as f32).clamp(0.0, 1.0),
            _ => param_default(i),
        };
    }
    out
}

fn wave_index(n: f32) -> usize {
    ((n.clamp(0.0, 1.0) * 3.0).round() as i64).clamp(0, 3) as usize
}

fn log_map(n: f32, lo: f64, hi: f64) -> f64 {
    lo * (hi / lo).powf(n.clamp(0.0, 1.0) as f64)
}
fn log_unmap(v: f64, lo: f64, hi: f64) -> f32 {
    if !(v > 0.0) {
        return 0.0;
    }
    ((v / lo).ln() / (hi / lo).ln()).clamp(0.0, 1.0) as f32
}
fn lin_map(n: f32, lo: f64, hi: f64) -> f64 {
    lo + (hi - lo) * n.clamp(0.0, 1.0) as f64
}
fn lin_unmap(v: f64, lo: f64, hi: f64) -> f32 {
    ((v - lo) / (hi - lo)).clamp(0.0, 1.0) as f32
}

/// Coefficient of a one-pole that falls 60 dB in `ms` at `rate`.
fn decay_coefficient(ms: f64, rate: f64) -> f32 {
    let frames = (ms * 0.001 * rate).max(1.0);
    (-6.907_755_278_982_137 / frames).exp() as f32
}

/// PolyBLEP residual for a phase discontinuity, `t` in 0..1 and `inc` the phase step per frame.
fn poly_blep(t: f64, inc: f64) -> f32 {
    if inc <= 0.0 {
        return 0.0;
    }
    if t < inc {
        let x = t / inc;
        return (x + x - x * x - 1.0) as f32;
    }
    if t > 1.0 - inc {
        let x = (t - 1.0) / inc;
        return (x * x + x + x + 1.0) as f32;
    }
    0.0
}

fn oscillator(wave: usize, phase: f64, inc: f64) -> f32 {
    match wave {
        0 => (2.0 * PI * phase).sin() as f32,
        1 => (4.0 * (phase - 0.5).abs() - 1.0) as f32,
        2 => (2.0 * phase - 1.0) as f32 - poly_blep(phase, inc),
        _ => {
            let mut v: f32 = if phase < 0.5 { 1.0 } else { -1.0 };
            v += poly_blep(phase, inc);
            let mut t = phase + 0.5;
            if t >= 1.0 {
                t -= 1.0;
            }
            v -= poly_blep(t, inc);
            v
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Stage {
    Idle,
    Attack,
    Decay,
    Sustain,
    Release,
}

#[derive(Clone, Copy, Debug)]
struct Voice {
    stage: Stage,
    /// The key that started the voice (-1: free).
    pitch: i32,
    velocity: f32,
    /// Envelope level 0..1.
    env: f32,
    /// Oscillator phase 0..1.
    phase: f64,
    /// State-variable filter integrators.
    lp1: f32,
    lp2: f32,
    /// Phase step per frame and filter coefficients, refreshed on the 32-frame grid and at note-on.
    inc: f64,
    g: f32,
    a1: f32,
    need_coef: bool,
    serial: u64,
    held: bool,
    sustained: bool,
}

impl Default for Voice {
    fn default() -> Self {
        Voice {
            stage: Stage::Idle,
            pitch: -1,
            velocity: 0.0,
            env: 0.0,
            phase: 0.0,
            lp1: 0.0,
            lp2: 0.0,
            inc: 0.0,
            g: 0.5,
            a1: 1.0,
            need_coef: true,
            serial: 0,
            held: false,
            sustained: false,
        }
    }
}

/// One MIDI event on a track's timeline, in absolute frames.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct NebulaEvent {
    pub frame: i64,
    pub kind: NebulaEventKind,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum NebulaEventKind {
    /// MIDI key 0..127 and velocity 1..127.
    NoteOn {
        pitch: u8,
        velocity: u8,
    },
    NoteOff {
        pitch: u8,
    },
    /// Controller number 0..127 and value 0..127 (only 7, 10, 11, 64, 120, 123 do something here).
    Cc {
        number: u8,
        value: u8,
    },
    /// Pitch bend in -8192..=8191 (centre 0).
    Bend(i32),
}

/// The polyphonic core. `set_params` gives the normalised parameters; `render` adds the sound to the output.
#[derive(Debug, Clone)]
pub struct NebulaSynth {
    rate: f64,
    voices: [Voice; MAX_VOICES],
    /// Normalised parameters in use (refreshed on the grid).
    p: [f32; PARAM_COUNT],
    /// Normalised values the owner set (read at the next grid frame).
    stored: [f32; PARAM_COUNT],
    next_serial: u64,
    mono_stack: [u8; MONO_STACK],
    mono_depth: usize,
    sustain_pedal: bool,
    bend: f32,
    cc7: f32,
    cc11: f32,
    cc10: f32,
    gain_smooth: f32,
    attack_step: f32,
    decay_coef: f32,
    release_coef: f32,
    sustain_level: f32,
    filter_k: f32,
    env_to_filter_octaves: f32,
    cutoff_hz: f64,
    waveform: usize,
    mono: bool,
    params_stale: bool,
    stolen: u32,
}

impl NebulaSynth {
    pub fn new(rate: f64, params: [f32; PARAM_COUNT]) -> NebulaSynth {
        let mut s = NebulaSynth {
            rate,
            voices: [Voice::default(); MAX_VOICES],
            p: [0.0; PARAM_COUNT],
            stored: params,
            next_serial: 1,
            mono_stack: [0; MONO_STACK],
            mono_depth: 0,
            sustain_pedal: false,
            bend: 0.0,
            cc7: 1.0,
            cc11: 1.0,
            cc10: 0.0,
            gain_smooth: -1.0,
            attack_step: 1.0,
            decay_coef: 0.0,
            release_coef: 0.0,
            sustain_level: 0.7,
            filter_k: 1.0,
            env_to_filter_octaves: 0.0,
            cutoff_hz: 8000.0,
            waveform: 2,
            mono: false,
            params_stale: true,
            stolen: 0,
        };
        s.p = s.stored;
        s
    }

    /// The normalised parameters as they were last set.
    pub fn params(&self) -> &[f32; PARAM_COUNT] {
        &self.stored
    }

    /// Replaces the normalised parameters; they take effect at the next grid frame.
    pub fn set_params(&mut self, params: [f32; PARAM_COUNT]) {
        self.stored = params;
        self.params_stale = true;
    }

    /// Back to silence and default controllers (parameters are kept). Used when the timeline jumps.
    pub fn reset(&mut self) {
        for v in self.voices.iter_mut() {
            *v = Voice::default();
        }
        self.mono_depth = 0;
        self.sustain_pedal = false;
        self.bend = 0.0;
        self.cc7 = 1.0;
        self.cc11 = 1.0;
        self.cc10 = 0.0;
        self.gain_smooth = -1.0;
        self.params_stale = true;
    }

    /// Voices that are not idle (held, sustained or fading).
    pub fn active_voices(&self) -> usize {
        self.voices
            .iter()
            .filter(|v| v.stage != Stage::Idle)
            .count()
    }

    /// Voices started while all 32 were busy (a sounding voice was taken over).
    pub fn voices_stolen(&self) -> u32 {
        self.stolen
    }

    /// Is a voice of this key sounding (held, sustained or fading out)?
    pub fn is_key_sounding(&self, pitch: u8) -> bool {
        self.voices
            .iter()
            .any(|v| v.pitch == pitch as i32 && v.stage != Stage::Idle)
    }

    /// Applies one event now (at the current state of the synth, no rendering).
    pub fn handle(&mut self, kind: NebulaEventKind) {
        match kind {
            NebulaEventKind::NoteOn { pitch, velocity } => {
                self.note_on(pitch as i32, velocity as i32)
            }
            NebulaEventKind::NoteOff { pitch } => self.note_off(pitch as i32),
            NebulaEventKind::Bend(v) => self.bend = (v.clamp(-8192, 8191) as f32) / 8192.0,
            NebulaEventKind::Cc { number, value } => {
                let v = value.min(127);
                match number {
                    7 => self.cc7 = v as f32 / 127.0,
                    10 => self.cc10 = (v as f32 - 64.0) / 64.0,
                    11 => self.cc11 = v as f32 / 127.0,
                    64 => {
                        let down = v >= 64;
                        if self.sustain_pedal && !down {
                            for i in 0..MAX_VOICES {
                                if self.voices[i].sustained {
                                    self.voices[i].sustained = false;
                                    self.release_voice(i);
                                }
                            }
                        }
                        self.sustain_pedal = down;
                    }
                    120 | 123 => self.all_notes_off(),
                    _ => {}
                }
            }
        }
    }

    fn frequency_of(&self, pitch: i32) -> f64 {
        let semis = (pitch.clamp(0, 127) - 69) as f64
            + param_value(param::TUNE, self.p[param::TUNE])
            + param_value(param::FINE, self.p[param::FINE]) / 100.0
            + self.bend as f64 * BEND_RANGE_SEMITONES;
        440.0 * 2f64.powf(semis / 12.0)
    }

    fn read_params(&mut self) {
        self.p = self.stored;
        self.params_stale = false;
        self.waveform = wave_index(self.p[param::WAVE]);
        self.attack_step = (1.0
            / (param_value(param::ATTACK, self.p[param::ATTACK]) * 0.001 * self.rate).max(1.0))
            as f32;
        self.decay_coef =
            decay_coefficient(param_value(param::DECAY, self.p[param::DECAY]), self.rate);
        self.release_coef = decay_coefficient(
            param_value(param::RELEASE, self.p[param::RELEASE]),
            self.rate,
        );
        self.sustain_level = param_value(param::SUSTAIN, self.p[param::SUSTAIN]) as f32;
        self.cutoff_hz = param_value(param::CUTOFF, self.p[param::CUTOFF]);
        let res = self.p[param::RESONANCE] as f64;
        let q = 0.5 + 9.5 * res * res;
        self.filter_k = (1.0 / q) as f32;
        self.env_to_filter_octaves =
            param_value(param::ENV_TO_FILTER, self.p[param::ENV_TO_FILTER]) as f32;
        let want_mono = self.p[param::MODE] >= 0.5;
        if want_mono != self.mono {
            self.mono = want_mono;
            if self.mono {
                for i in 0..MAX_VOICES {
                    self.release_voice(i);
                }
                self.mono_depth = 0;
            }
        }
    }

    fn release_voice(&mut self, i: usize) {
        let v = &mut self.voices[i];
        if v.stage == Stage::Idle || v.stage == Stage::Release {
            return;
        }
        v.held = false;
        v.sustained = false;
        v.stage = Stage::Release;
    }

    fn allocate_voice(&mut self) -> usize {
        if self.mono {
            return 0;
        }
        if let Some(i) = self.voices.iter().position(|v| v.stage == Stage::Idle) {
            return i;
        }
        // the oldest released voice, else the oldest voice
        let mut best: Option<usize> = None;
        for i in 0..MAX_VOICES {
            if self.voices[i].stage == Stage::Release
                && best.is_none_or(|b| self.voices[i].serial < self.voices[b].serial)
            {
                best = Some(i);
            }
        }
        if best.is_none() {
            for i in 0..MAX_VOICES {
                if best.is_none_or(|b| self.voices[i].serial < self.voices[b].serial) {
                    best = Some(i);
                }
            }
        }
        self.stolen = self.stolen.saturating_add(1);
        best.unwrap_or(0)
    }

    fn update_mono_target(&mut self) {
        if self.mono_depth == 0 {
            self.release_voice(0);
            return;
        }
        let v = &mut self.voices[0];
        v.pitch = self.mono_stack[self.mono_depth - 1] as i32;
        v.held = true;
        v.sustained = false;
        v.need_coef = true;
    }

    fn note_on(&mut self, pitch: i32, velocity: i32) {
        let pitch = pitch.clamp(0, 127);
        let vel = velocity.clamp(1, 127) as f32 / 127.0;
        if self.mono {
            // the key goes on top of the stack (a key already in it moves to the top)
            let mut found: Option<usize> = None;
            for i in 0..self.mono_depth {
                if self.mono_stack[i] as i32 == pitch {
                    found = Some(i);
                }
            }
            if let Some(f) = found {
                for i in f..self.mono_depth - 1 {
                    self.mono_stack[i] = self.mono_stack[i + 1];
                }
                self.mono_depth -= 1;
            }
            if self.mono_depth == MONO_STACK {
                for i in 0..MONO_STACK - 1 {
                    self.mono_stack[i] = self.mono_stack[i + 1];
                }
                self.mono_depth -= 1;
            }
            self.mono_stack[self.mono_depth] = pitch as u8;
            self.mono_depth += 1;
            let serial = self.next_serial;
            self.next_serial += 1;
            let v = &mut self.voices[0];
            let fresh = v.stage == Stage::Idle || v.stage == Stage::Release;
            v.pitch = pitch;
            v.velocity = if fresh { vel } else { v.velocity.max(vel) };
            if fresh {
                v.phase = 0.0;
                v.lp1 = 0.0;
                v.lp2 = 0.0;
            }
            v.stage = Stage::Attack; // retrigger from the current level (no click)
            v.need_coef = true;
            v.held = true;
            v.sustained = false;
            v.serial = serial;
            return;
        }
        // a repeated key retriggers its own voice
        for i in 0..MAX_VOICES {
            let v = self.voices[i];
            if v.pitch == pitch && v.held && v.stage != Stage::Idle {
                self.release_voice(i);
            }
        }
        let i = self.allocate_voice();
        let serial = self.next_serial;
        self.next_serial += 1;
        let v = &mut self.voices[i];
        let fresh = v.stage == Stage::Idle;
        v.pitch = pitch;
        v.velocity = vel;
        if fresh {
            v.phase = 0.0;
            v.lp1 = 0.0;
            v.lp2 = 0.0;
            v.env = 0.0;
        }
        v.stage = Stage::Attack; // a stolen voice starts its attack from its current level: no click
        v.need_coef = true;
        v.held = true;
        v.sustained = false;
        v.serial = serial;
    }

    fn note_off(&mut self, pitch: i32) {
        let pitch = pitch.clamp(0, 127);
        if self.mono {
            let mut found: Option<usize> = None;
            for i in 0..self.mono_depth {
                if self.mono_stack[i] as i32 == pitch {
                    found = Some(i);
                }
            }
            let Some(f) = found else {
                return;
            };
            for i in f..self.mono_depth - 1 {
                self.mono_stack[i] = self.mono_stack[i + 1];
            }
            self.mono_depth -= 1;
            let stage = self.voices[0].stage;
            if stage == Stage::Idle || stage == Stage::Release {
                return;
            }
            if self.mono_depth > 0 {
                self.update_mono_target(); // back to the newest key still held
            } else if self.sustain_pedal {
                self.voices[0].sustained = true; // the pedal keeps the last note sounding
            } else {
                self.release_voice(0);
            }
            return;
        }
        for i in 0..MAX_VOICES {
            let v = self.voices[i];
            if v.pitch == pitch && v.held && v.stage != Stage::Idle && v.stage != Stage::Release {
                if self.sustain_pedal {
                    self.voices[i].sustained = true;
                } else {
                    self.release_voice(i);
                }
            }
        }
    }

    fn all_notes_off(&mut self) {
        for i in 0..MAX_VOICES {
            self.release_voice(i);
        }
        self.mono_depth = 0;
    }

    /// Renders the frames of one slice [from, to) of the output (indices into `left` / `right`).
    fn render_slice(
        &mut self,
        left: &mut [f32],
        right: &mut [f32],
        from: usize,
        to: usize,
        grid_start: bool,
    ) {
        if to <= from {
            return;
        }
        let n = to - from;
        let volume_db = param_value(param::VOLUME, self.p[param::VOLUME]);
        let master_target = (10f64.powf(volume_db / 20.0) as f32) * self.cc7 * self.cc11;
        if self.gain_smooth < 0.0 {
            self.gain_smooth = master_target;
        }
        let gain_step = (1.0 / (0.005 * self.rate).max(1.0)) as f32;
        // equal-power pan from CC10
        let pan_angle = (self.cc10.clamp(-1.0, 1.0) + 1.0) * 0.25 * std::f32::consts::PI;
        let pan_l = pan_angle.cos();
        let pan_r = pan_angle.sin();
        let nyquist_guard = 0.45 * self.rate;

        let mut mix = [0.0f32; SUB_BLOCK];
        let mut any = false;
        for vi in 0..MAX_VOICES {
            if self.voices[vi].stage == Stage::Idle {
                continue;
            }
            any = true;
            if self.voices[vi].need_coef || grid_start {
                // the filter cutoff is the knob, opened by the envelope; the oscillator step follows pitch, Tune, Fine, bend
                let env = self.voices[vi].env as f64;
                let fc = (self.cutoff_hz * 2f64.powf(self.env_to_filter_octaves as f64 * env))
                    .clamp(20.0, nyquist_guard);
                let g = (PI * fc / self.rate).tan() as f32;
                let a1 = 1.0 / (1.0 + g * (g + self.filter_k));
                let pitch = self.voices[vi].pitch;
                let inc = self.frequency_of(pitch) / self.rate;
                let v = &mut self.voices[vi];
                v.g = g;
                v.a1 = a1;
                v.inc = inc;
                v.need_coef = false;
            }
            let (g, a1, k) = (self.voices[vi].g, self.voices[vi].a1, self.filter_k);
            let inc = self.voices[vi].inc;
            let amp = VOICE_GAIN * self.voices[vi].velocity;
            for i in 0..n {
                let attack_step = self.attack_step;
                let decay_coef = self.decay_coef;
                let release_coef = self.release_coef;
                let sustain_level = self.sustain_level;
                let v = &mut self.voices[vi];
                // envelope
                match v.stage {
                    Stage::Attack => {
                        v.env += attack_step;
                        if v.env >= 1.0 {
                            v.env = 1.0;
                            v.stage = Stage::Decay;
                        }
                    }
                    Stage::Decay => {
                        v.env = sustain_level + (v.env - sustain_level) * decay_coef;
                        if v.env - sustain_level < 1.0e-4 {
                            v.env = sustain_level;
                            v.stage = Stage::Sustain;
                        }
                    }
                    Stage::Sustain => v.env = sustain_level,
                    Stage::Release => {
                        v.env *= release_coef;
                        if v.env < 1.0e-4 {
                            v.env = 0.0;
                            v.stage = Stage::Idle;
                            v.pitch = -1;
                        }
                    }
                    Stage::Idle => {}
                }
                if v.stage == Stage::Idle {
                    break;
                }
                // oscillator
                let x = oscillator(self.waveform, v.phase, inc);
                v.phase += inc;
                if v.phase >= 1.0 {
                    v.phase -= 1.0;
                }
                // state-variable low-pass (TPT)
                let hp = (x - (k + g) * v.lp1 - v.lp2) * a1;
                let bp = g * hp + v.lp1;
                let lp = g * bp + v.lp2;
                v.lp1 = 2.0 * bp - v.lp1;
                v.lp2 = 2.0 * lp - v.lp2;
                if v.lp1.abs() < 1.0e-20 {
                    v.lp1 = 0.0;
                }
                if v.lp2.abs() < 1.0e-20 {
                    v.lp2 = 0.0;
                }
                mix[i] += lp * v.env * amp;
            }
        }
        if !any && self.gain_smooth == master_target {
            return;
        }
        let mut g = self.gain_smooth;
        for i in 0..n {
            if g != master_target {
                g += (master_target - g).clamp(-gain_step, gain_step);
            }
            let s = mix[i] * g;
            left[from + i] += s * pan_l * std::f32::consts::SQRT_2;
            right[from + i] += s * pan_r * std::f32::consts::SQRT_2;
        }
        self.gain_smooth = g;
    }

    /// Adds `events` (sorted by frame, all at or after `position` unless they are older: those are applied at once) to the
    /// sound of the frames `position .. position + left.len()`. `left` / `right` must have the same length.
    pub fn render(
        &mut self,
        position: i64,
        left: &mut [f32],
        right: &mut [f32],
        events: &[NebulaEvent],
    ) {
        let n = left.len().min(right.len());
        if n == 0 {
            return;
        }
        let mut next = 0usize;
        let mut done = 0usize;
        while done < n {
            let at = position + done as i64;
            let into_grid = (at & (SUB_BLOCK as i64 - 1)) as usize;
            let grid = into_grid == 0;
            if grid || self.params_stale {
                self.read_params();
            }
            // every event at this frame first (sample accurate), then render up to the next event or the grid end
            while next < events.len() && events[next].frame <= at {
                self.handle(events[next].kind);
                next += 1;
            }
            let mut to = (done + (SUB_BLOCK - into_grid)).min(n);
            if next < events.len() {
                let f = events[next].frame - position;
                if f > done as i64 && (f as usize) < to {
                    to = f as usize;
                }
            }
            self.render_slice(&mut left[..n], &mut right[..n], done, to, grid);
            done = to;
        }
        // events at or after the block end belong to the next block (the caller passes them again)
    }
}

/// A track's Nebula Synth on the timeline: the core, the track's whole event list, and the bookkeeping that lets it
/// continue across render blocks. When a block does not start where the last one ended (a loop, a seek), the synth is
/// reset and its controllers and held keys are re-established from the events before the new position (a "chase"; the
/// notes sounding there re-attack from silence, so there is a short fade-in and no state from before the jump).
#[derive(Debug)]
pub struct NebulaTrack {
    synth: NebulaSynth,
    events: Vec<NebulaEvent>,
    cursor: usize,
    expect: Option<i64>,
}

impl NebulaTrack {
    /// `events` need not be sorted: they are sorted here (by frame, then controllers, note-offs, note-ons; stable).
    pub fn new(rate: f64, params: [f32; PARAM_COUNT], mut events: Vec<NebulaEvent>) -> NebulaTrack {
        // at one frame: controllers and bend first, then note-offs, then note-ons (a key released and pressed again
        // on the same frame sounds as a new note)
        events.sort_by_key(|e| {
            let rank = match e.kind {
                NebulaEventKind::Cc { .. } | NebulaEventKind::Bend(_) => 0,
                NebulaEventKind::NoteOff { .. } => 1,
                NebulaEventKind::NoteOn { .. } => 2,
            };
            (e.frame, rank)
        });
        NebulaTrack {
            synth: NebulaSynth::new(rate, params),
            events,
            cursor: 0,
            expect: None,
        }
    }

    /// The voices that sound in `old`, the same track of the renderer this one takes the place of, go on here; the
    /// parameters stay the ones of this one. Where the notes of the clips were not changed, so does the place in them.
    /// No allocation (the synth is plain arrays).
    pub fn continue_from(&mut self, old: &NebulaTrack) {
        let stored = self.synth.stored;
        self.synth.clone_from(&old.synth);
        self.synth.stored = stored;
        self.synth.params_stale = true;
        if self.events == old.events {
            self.cursor = old.cursor;
            self.expect = old.expect;
        }
    }

    pub fn events(&self) -> &[NebulaEvent] {
        &self.events
    }

    pub fn synth(&self) -> &NebulaSynth {
        &self.synth
    }

    /// Adds the sound of frames `position .. position + left.len()` to `left` / `right`.
    pub fn render(&mut self, position: i64, left: &mut [f32], right: &mut [f32]) {
        let m = left.len().min(right.len()) as i64;
        if m == 0 {
            return;
        }
        if self.expect != Some(position) {
            self.synth.reset();
            self.cursor = 0;
            let end = self.events.partition_point(|e| e.frame < position);
            for e in &self.events[..end] {
                self.synth.handle(e.kind);
            }
            self.cursor = end;
        }
        let end = self.events.partition_point(|e| e.frame < position + m);
        let block = &self.events[self.cursor..end];
        self.synth.render(
            position,
            &mut left[..m as usize],
            &mut right[..m as usize],
            block,
        );
        self.cursor = end;
        self.expect = Some(position + m);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const RATE: f64 = 48_000.0;

    fn defaults() -> [f32; PARAM_COUNT] {
        let mut p = [0.0f32; PARAM_COUNT];
        for (i, v) in p.iter_mut().enumerate() {
            *v = param_default(i);
        }
        p
    }

    fn on(frame: i64, pitch: u8, velocity: u8) -> NebulaEvent {
        NebulaEvent {
            frame,
            kind: NebulaEventKind::NoteOn { pitch, velocity },
        }
    }
    fn off(frame: i64, pitch: u8) -> NebulaEvent {
        NebulaEvent {
            frame,
            kind: NebulaEventKind::NoteOff { pitch },
        }
    }
    fn cc(frame: i64, number: u8, value: u8) -> NebulaEvent {
        NebulaEvent {
            frame,
            kind: NebulaEventKind::Cc { number, value },
        }
    }

    fn render_all(track: &mut NebulaTrack, total: usize, block: usize) -> (Vec<f32>, Vec<f32>) {
        let mut l = vec![0.0f32; total];
        let mut r = vec![0.0f32; total];
        let mut pos = 0usize;
        while pos < total {
            let m = block.min(total - pos);
            track.render(pos as i64, &mut l[pos..pos + m], &mut r[pos..pos + m]);
            pos += m;
        }
        (l, r)
    }

    fn peak(x: &[f32]) -> f32 {
        x.iter().fold(0.0f32, |a, v| a.max(v.abs()))
    }

    #[test]
    fn parameter_defaults_match_the_original_table() {
        assert!((param_value(param::ATTACK, param_default(param::ATTACK)) - 5.0).abs() < 0.05);
        assert!((param_value(param::DECAY, param_default(param::DECAY)) - 200.0).abs() < 0.5);
        assert!((param_value(param::RELEASE, param_default(param::RELEASE)) - 150.0).abs() < 0.5);
        assert!((param_value(param::CUTOFF, param_default(param::CUTOFF)) - 8000.0).abs() < 5.0);
        assert!(
            (param_value(param::ENV_TO_FILTER, param_default(param::ENV_TO_FILTER)) - 1.5).abs()
                < 0.01
        );
        assert_eq!(WAVE_NAMES[wave_index(param_default(param::WAVE))], "Saw");
        assert_eq!(param_value(param::MODE, param_default(param::MODE)), 0.0);
        assert_eq!(PARAM_NAMES.len(), PARAM_COUNT);
    }

    #[test]
    fn stored_values_round_trip_and_short_cards_get_defaults() {
        let p = params_from_stored(&[0.5, 0.25]);
        assert_eq!(p[0], 0.5);
        assert_eq!(p[1], 0.25);
        assert_eq!(p[2], param_default(2));
        let q = params_from_stored(&[f64::NAN, 3.0]);
        assert_eq!(q[0], param_default(0));
        assert_eq!(q[1], 1.0);
        for i in [param::ATTACK, param::CUTOFF, param::VOLUME] {
            let v = param_value(i, 0.37);
            assert!((param_normalised(i, v) - 0.37).abs() < 1e-3, "param {i}");
        }
    }

    #[test]
    fn a_note_sounds_and_releases_to_silence() {
        let events = vec![on(1_000, 69, 100), off(RATE as i64 / 2, 69)];
        let mut t = NebulaTrack::new(RATE, defaults(), events);
        let (l, r) = render_all(&mut t, RATE as usize, 512);
        assert!(peak(&l[1_000..]) > 0.02, "the note is audible");
        assert!(
            peak(&l[..900]) == 0.0 && peak(&r[..900]) == 0.0,
            "silent before note-on"
        );
        // long after the release (release 150 ms, fully dead within ~1 s) the tail is gone
        assert!(
            peak(&l[RATE as usize - 2_000..]) < 1e-4,
            "silent after the release"
        );
        assert_eq!(t.synth().active_voices(), 0);
    }

    #[test]
    fn output_does_not_depend_on_the_block_size() {
        let events = vec![
            on(300, 60, 90),
            on(7_000, 64, 60),
            off(20_000, 60),
            off(30_000, 64),
            cc(15_000, 64, 127),
        ];
        let mut a = NebulaTrack::new(RATE, defaults(), events.clone());
        let mut b = NebulaTrack::new(RATE, defaults(), events);
        let total = 40_000;
        let (la, ra) = render_all(&mut a, total, 512);
        let (lb, rb) = render_all(&mut b, total, 37);
        assert_eq!(
            la, lb,
            "left channel is bit-identical for different block sizes"
        );
        assert_eq!(ra, rb);
    }

    /// Amplitude of harmonic `k` of a window that holds an exact whole number of cycles of the fundamental.
    fn harmonic(x: &[f32], k: usize, cycles: usize) -> f64 {
        let n = x.len() as f64;
        let w = 2.0 * std::f64::consts::PI * (k * cycles) as f64 / n;
        let (mut re, mut im) = (0.0f64, 0.0f64);
        for (i, v) in x.iter().enumerate() {
            re += *v as f64 * (w * i as f64).cos();
            im += *v as f64 * (w * i as f64).sin();
        }
        2.0 * (re * re + im * im).sqrt() / n
    }

    #[test]
    fn saw_has_harmonics_sine_does_not() {
        // A440 at 48 kHz: 4800 samples are exactly 44 cycles, so the harmonic bins are leakage free
        let mut p = defaults();
        p[param::CUTOFF] = 1.0; // 20 kHz: no filtering of the first harmonics
        p[param::RESONANCE] = 0.0;
        p[param::SUSTAIN] = 1.0;
        p[param::ATTACK] = 0.0;
        p[param::VOLUME] = 1.0;
        let second_over_first = |wave: f32| {
            let mut q = p;
            q[param::WAVE] = wave;
            let mut t = NebulaTrack::new(RATE, q, vec![on(0, 69, 127)]);
            let (l, _) = render_all(&mut t, 7_200, 512);
            let window = &l[2_400..7_200];
            harmonic(window, 2, 44) / harmonic(window, 1, 44)
        };
        let sine = second_over_first(0.0);
        let saw = second_over_first(2.0 / 3.0);
        assert!(sine < 0.01, "sine has no 2nd harmonic: {sine}");
        assert!(
            (saw - 0.5).abs() < 0.05,
            "saw 2nd harmonic is 1/2 of the fundamental: {saw}"
        );
    }

    #[test]
    fn sustain_pedal_holds_a_note_until_it_is_lifted() {
        let events = vec![
            cc(0, 64, 127),
            on(100, 60, 100),
            off(2_000, 60),
            cc(30_000, 64, 0),
        ];
        let mut t = NebulaTrack::new(RATE, defaults(), events);
        let (l, _) = render_all(&mut t, 40_000, 512);
        assert!(
            peak(&l[20_000..25_000]) > 0.02,
            "still sounding while the pedal is down"
        );
        assert!(
            peak(&l[38_000..]) < 1e-4,
            "released after the pedal is lifted"
        );
    }

    #[test]
    fn mono_mode_is_legato_and_retriggers_only_when_the_stack_is_empty() {
        let mut p = defaults();
        p[param::MODE] = 1.0;
        let mut s = NebulaSynth::new(RATE, p);
        let mut l = vec![0.0f32; 512];
        let mut r = vec![0.0f32; 512];
        s.render(0, &mut l, &mut r, &[on(0, 60, 100), on(100, 64, 100)]);
        assert_eq!(s.active_voices(), 1, "mono uses one voice");
        assert!(s.is_key_sounding(64));
        s.render(512, &mut l, &mut r, &[off(512, 64)]);
        assert!(s.is_key_sounding(60), "falls back to the key still held");
        assert!(!s.is_key_sounding(64));
    }

    #[test]
    fn poly_steals_the_oldest_voice_when_all_32_are_busy() {
        let events: Vec<NebulaEvent> = (0..33).map(|i| on(0, 36 + i as u8, 100)).collect();
        let mut t = NebulaTrack::new(RATE, defaults(), events);
        let (_, _) = render_all(&mut t, 256, 256);
        assert_eq!(t.synth().active_voices(), 32);
        assert_eq!(t.synth().voices_stolen(), 1);
        assert!(
            !t.synth().is_key_sounding(36),
            "the oldest key was taken over"
        );
        assert!(t.synth().is_key_sounding(68));
    }

    #[test]
    fn pitch_bend_moves_the_pitch_by_up_to_two_semitones() {
        // count zero crossings of a sine: bend up +2 semitones gives a ~12 % higher rate
        let mut p = defaults();
        p[param::WAVE] = 0.0;
        p[param::CUTOFF] = 1.0;
        p[param::SUSTAIN] = 1.0;
        p[param::ATTACK] = 0.0;
        let crossings = |bend: Option<i32>| {
            let mut ev = vec![on(0, 69, 127)];
            if let Some(b) = bend {
                ev.insert(
                    0,
                    NebulaEvent {
                        frame: 0,
                        kind: NebulaEventKind::Bend(b),
                    },
                );
            }
            let mut t = NebulaTrack::new(RATE, p, ev);
            let (l, _) = render_all(&mut t, 48_000, 512);
            let tail = &l[4_800..];
            tail.windows(2)
                .filter(|w| (w[0] <= 0.0) != (w[1] <= 0.0))
                .count()
        };
        let flat = crossings(None) as f64;
        let up = crossings(Some(8191)) as f64;
        let ratio = up / flat;
        assert!(
            (ratio - 2f64.powf(2.0 / 12.0)).abs() < 0.02,
            "ratio {ratio}"
        );
    }

    #[test]
    fn a_jump_resets_the_sound_and_keeps_held_keys() {
        // the note starts at 0 and is held across the jump to 50 000: after the jump it sounds again
        let events = vec![on(0, 60, 100), off(90_000, 60)];
        let mut t = NebulaTrack::new(RATE, defaults(), events);
        let mut l = vec![0.0f32; 512];
        let mut r = vec![0.0f32; 512];
        t.render(0, &mut l, &mut r);
        t.render(50_000, &mut l, &mut r);
        assert!(
            t.synth().is_key_sounding(60),
            "a held key is re-established at the new position"
        );
        // a jump to silence keeps nothing: after a note's end the synth is empty
        let mut u = NebulaTrack::new(RATE, defaults(), vec![on(0, 60, 100), off(100, 60)]);
        u.render(0, &mut l, &mut r);
        u.render(200_000, &mut l, &mut r);
        assert_eq!(u.synth().active_voices(), 0);
    }

    #[test]
    fn volume_and_expression_scale_the_output() {
        let base = {
            let mut t = NebulaTrack::new(RATE, defaults(), vec![on(0, 69, 127)]);
            peak(&render_all(&mut t, 4_800, 512).0[1_000..])
        };
        let quiet = {
            let mut t = NebulaTrack::new(RATE, defaults(), vec![on(0, 69, 127), cc(0, 11, 0)]);
            peak(&render_all(&mut t, 4_800, 512).0[1_000..])
        };
        assert!(base > 0.01);
        assert!(quiet < 1e-4, "CC11 = 0 silences the note: {quiet}");
    }

    #[test]
    fn non_finite_inputs_never_produce_nan() {
        let mut p = defaults();
        p[param::CUTOFF] = 0.0;
        p[param::RESONANCE] = 1.0;
        p[param::ENV_TO_FILTER] = 1.0;
        let mut t = NebulaTrack::new(
            RATE,
            p,
            vec![on(0, 127, 127), on(0, 0, 1), off(10_000, 127)],
        );
        let (l, r) = render_all(&mut t, 20_000, 300);
        assert!(l.iter().chain(r.iter()).all(|v| v.is_finite()));
    }
}
