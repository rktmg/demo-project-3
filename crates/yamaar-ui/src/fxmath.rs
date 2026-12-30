//! Display-side effect maths: the documented parameter tables (normalised 0..1 ↔ real units), defaults and the response
//! formulas the editor draws. The GUI crates must not depend on the audio engine or DSP crates, so these small pure
//! functions are kept here; `yamaar-app` has a test that compares them with the DSP crate so they cannot drift.
use std::f64::consts::PI;
use yamaar_core::units::{lin_map, lin_unmap, log_map, log_unmap};

pub const EQ_BANDS: usize = 4;
pub const EQ_PARAMS: usize = EQ_BANDS * 3 + 1;
pub const EQ_OUTPUT: usize = EQ_BANDS * 3;
pub const COMP_THRESHOLD: usize = 0;
pub const COMP_RATIO: usize = 1;
pub const COMP_ATTACK: usize = 2;
pub const COMP_RELEASE: usize = 3;
pub const COMP_MAKEUP: usize = 4;
pub const COMP_KNEE: usize = 5;
pub const COMP_PARAMS: usize = 6;
pub const REVERB_SIZE: usize = 0;
pub const REVERB_DAMPING: usize = 1;
pub const REVERB_WET: usize = 2;
pub const REVERB_DRY: usize = 3;
pub const REVERB_WIDTH: usize = 4;
pub const REVERB_PARAMS: usize = 5;
pub const DELAY_TIME: usize = 0;
pub const DELAY_FEEDBACK: usize = 1;
pub const DELAY_WET: usize = 2;
pub const DELAY_DRY: usize = 3;
pub const DELAY_SYNC: usize = 4;
pub const DELAY_DIVISION: usize = 5;
pub const DELAY_TONE: usize = 6;
pub const DELAY_PARAMS: usize = 7;
pub const DELAY_MAX_SECONDS: f64 = 4.0;
pub const DELAY_DIVISION_BEATS: [f64; 13] = [
    0.125,
    1.0 / 6.0,
    0.25,
    0.375,
    1.0 / 3.0,
    0.5,
    0.75,
    2.0 / 3.0,
    1.0,
    1.5,
    2.0,
    3.0,
    4.0,
];

fn n01(n: f32) -> f64 {
    n.clamp(0.0, 1.0) as f64
}

pub fn division_index(n: f32) -> usize {
    let n = if n.is_finite() { n01(n) } else { 0.0 };
    ((n * 12.0).round() as usize).min(12)
}

pub fn eq_value(i: usize, n: f32) -> f64 {
    let n = if n.is_finite() {
        n01(n)
    } else {
        eq_default(i) as f64
    };
    if i == EQ_OUTPUT {
        return lin_map(n, -12.0, 12.0);
    }
    match i % 3 {
        0 => log_map(n, 20.0, 20000.0),
        1 => lin_map(n, -18.0, 18.0),
        _ => log_map(n, 0.3, 10.0),
    }
}

pub fn eq_default(i: usize) -> f32 {
    const FREQS: [f64; EQ_BANDS] = [100.0, 400.0, 2500.0, 8000.0];
    if i >= EQ_OUTPUT {
        return 0.5;
    }
    let band = i / 3;
    match i % 3 {
        0 => log_unmap(FREQS[band], 20.0, 20000.0) as f32,
        1 => 0.5,
        _ => log_unmap(
            if band == 0 || band == EQ_BANDS - 1 {
                0.707
            } else {
                1.0
            },
            0.3,
            10.0,
        ) as f32,
    }
}

pub fn comp_value(i: usize, n: f32) -> f64 {
    let n = if n.is_finite() {
        n01(n)
    } else {
        comp_default(i) as f64
    };
    match i {
        COMP_THRESHOLD => lin_map(n, -60.0, 0.0),
        COMP_RATIO => 1.0 + 19.0 * n * n,
        COMP_ATTACK => log_map(n, 0.1, 100.0),
        COMP_RELEASE => log_map(n, 10.0, 2000.0),
        COMP_MAKEUP => lin_map(n, 0.0, 24.0),
        COMP_KNEE => lin_map(n, 0.0, 12.0),
        _ => n,
    }
}

pub fn comp_default(i: usize) -> f32 {
    match i {
        COMP_THRESHOLD => lin_unmap(-18.0, -60.0, 0.0) as f32,
        COMP_RATIO => ((4.0f64 - 1.0) / 19.0).sqrt() as f32,
        COMP_ATTACK => log_unmap(10.0, 0.1, 100.0) as f32,
        COMP_RELEASE => log_unmap(150.0, 10.0, 2000.0) as f32,
        COMP_MAKEUP => 0.0,
        COMP_KNEE => lin_unmap(6.0, 0.0, 12.0) as f32,
        _ => 0.5,
    }
}

pub fn delay_value(i: usize, n: f32) -> f64 {
    let n = if n.is_finite() {
        n01(n)
    } else {
        delay_default(i) as f64
    };
    match i {
        DELAY_TIME => log_map(n, 1.0, 2000.0),
        DELAY_FEEDBACK => lin_map(n, 0.0, 0.95),
        DELAY_SYNC => {
            if n >= 0.5 {
                1.0
            } else {
                0.0
            }
        }
        DELAY_DIVISION => division_index(n as f32) as f64,
        DELAY_TONE => log_map(n, 500.0, 20000.0),
        _ => n,
    }
}

pub fn delay_default(i: usize) -> f32 {
    match i {
        DELAY_TIME => log_unmap(375.0, 1.0, 2000.0) as f32,
        DELAY_FEEDBACK => lin_unmap(0.35, 0.0, 0.95) as f32,
        DELAY_WET => 0.3,
        DELAY_DRY => 1.0,
        DELAY_SYNC => 1.0,
        DELAY_DIVISION => 6.0 / 12.0,
        DELAY_TONE => log_unmap(9000.0, 500.0, 20000.0) as f32,
        _ => 0.5,
    }
}

pub fn reverb_default(i: usize) -> f32 {
    [0.6, 0.5, 0.25, 1.0, 1.0].get(i).copied().unwrap_or(0.5)
}

pub fn default_params(tag: &str) -> Option<Vec<f32>> {
    Some(match tag {
        "eq" => (0..EQ_PARAMS).map(eq_default).collect(),
        "compressor" => (0..COMP_PARAMS).map(comp_default).collect(),
        "reverb" => (0..REVERB_PARAMS).map(reverb_default).collect(),
        "delay" => (0..DELAY_PARAMS).map(delay_default).collect(),
        "tune" => yamaar_fxparams::tune::default_params(),
        _ => return yamaar_fxparams::kit::find(tag).map(|k| k.defaults()),
    })
}

pub fn delay_time_seconds(p: &[f32], bpm: f64) -> f64 {
    let mut s = delay_value(DELAY_TIME, p[DELAY_TIME]) / 1000.0;
    if delay_value(DELAY_SYNC, p[DELAY_SYNC]) > 0.5 && bpm > 0.0 {
        s = DELAY_DIVISION_BEATS[delay_value(DELAY_DIVISION, p[DELAY_DIVISION]) as usize] * 60.0
            / bpm;
    }
    s.clamp(0.0005, DELAY_MAX_SECONDS)
}

/// Static compressor gain reduction (dB, ≥ 0).
pub fn gain_reduction_db(input_db: f64, threshold_db: f64, ratio: f64, knee_db: f64) -> f64 {
    let slope = 1.0 - 1.0 / ratio.max(1.0);
    let over = input_db - threshold_db;
    if knee_db > 0.0 && 2.0 * over.abs() <= knee_db {
        let x = over + knee_db * 0.5;
        return slope * x * x / (2.0 * knee_db);
    }
    if over > 0.0 {
        slope * over
    } else {
        0.0
    }
}

#[derive(Clone, Copy)]
enum Kind {
    Low,
    Peak,
    High,
}

fn kind(band: usize) -> Kind {
    if band == 0 {
        Kind::Low
    } else if band == EQ_BANDS - 1 {
        Kind::High
    } else {
        Kind::Peak
    }
}

/// Total EQ magnitude response in dB (RBJ biquads, all bands plus output gain).
pub fn eq_response_db(params: &[f32], freq: f64, fs: f64) -> f64 {
    let mut total = eq_value(EQ_OUTPUT, params[EQ_OUTPUT]);
    for b in 0..EQ_BANDS {
        let f = eq_value(b * 3, params[b * 3]).clamp(10.0, fs * 0.49);
        let a = 10f64.powf(eq_value(b * 3 + 1, params[b * 3 + 1]) / 40.0);
        let q = eq_value(b * 3 + 2, params[b * 3 + 2]).max(0.05);
        let w0 = 2.0 * PI * f / fs;
        let (sw, cw) = w0.sin_cos();
        let alpha = sw / (2.0 * q);
        let (b0, b1, b2, a0, a1, a2) = match kind(b) {
            Kind::Peak => (
                1.0 + alpha * a,
                -2.0 * cw,
                1.0 - alpha * a,
                1.0 + alpha / a,
                -2.0 * cw,
                1.0 - alpha / a,
            ),
            Kind::Low => {
                let s = 2.0 * a.sqrt() * alpha;
                (
                    a * ((a + 1.0) - (a - 1.0) * cw + s),
                    2.0 * a * ((a - 1.0) - (a + 1.0) * cw),
                    a * ((a + 1.0) - (a - 1.0) * cw - s),
                    (a + 1.0) + (a - 1.0) * cw + s,
                    -2.0 * ((a - 1.0) + (a + 1.0) * cw),
                    (a + 1.0) + (a - 1.0) * cw - s,
                )
            }
            Kind::High => {
                let s = 2.0 * a.sqrt() * alpha;
                (
                    a * ((a + 1.0) + (a - 1.0) * cw + s),
                    -2.0 * a * ((a - 1.0) + (a + 1.0) * cw),
                    a * ((a + 1.0) + (a - 1.0) * cw - s),
                    (a + 1.0) - (a - 1.0) * cw + s,
                    2.0 * ((a - 1.0) - (a + 1.0) * cw),
                    (a + 1.0) - (a - 1.0) * cw - s,
                )
            }
        };
        let (b0, b1, b2, a1, a2) = (b0 / a0, b1 / a0, b2 / a0, a1 / a0, a2 / a0);
        let w = 2.0 * PI * freq / fs;
        let (c1r, c1i) = (w.cos(), -w.sin());
        let (c2r, c2i) = ((2.0 * w).cos(), -(2.0 * w).sin());
        let nr = b0 + b1 * c1r + b2 * c2r;
        let ni = b1 * c1i + b2 * c2i;
        let dr = 1.0 + a1 * c1r + a2 * c2r;
        let di = a1 * c1i + a2 * c2i;
        total += 10.0
            * ((nr * nr + ni * ni) / (dr * dr + di * di).max(1e-30))
                .max(1e-30)
                .log10();
    }
    total
}
