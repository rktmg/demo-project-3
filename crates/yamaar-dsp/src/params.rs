//! Parameter tables: normalised (0..1, as stored) ↔ real units, defaults. These tables are the documented behaviour
//! of the original and double as test vectors.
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

/// Note divisions of the synced delay, in beats: 1/32, 1/16T, 1/16, 1/16D, 1/8T, 1/8, 1/8D, 1/4T, 1/4, 1/4D, 1/2, 1/2D, 1/1.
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

/// Division index selected by a normalised value.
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

/// Default normalised parameters of a new effect of this tag.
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

/// P2 smoothing: whether normalised parameter `i` of effect `tag` may glide from one value to the next. Switches,
/// selectors and keys jump (a value between two of their steps means nothing); unknown effects and indices: false.
pub fn param_glides(tag: &str, i: usize) -> bool {
    use yamaar_fxparams::tune;
    match tag {
        "eq" => i < EQ_PARAMS,
        "compressor" => i < COMP_PARAMS,
        "reverb" => i < REVERB_PARAMS,
        "delay" => i < DELAY_PARAMS && i != DELAY_SYNC && i != DELAY_DIVISION,
        "tune" => matches!(
            i,
            tune::SPEED
                | tune::HUMANIZE
                | tune::FLEX
                | tune::FORMANT
                | tune::MIX
                | tune::INPUT_GAIN
                | tune::OUTPUT_GAIN
                | tune::AMOUNT
                | tune::NATURALIZE
        ),
        _ => yamaar_fxparams::kit::find(tag)
            .and_then(|k| k.params.get(i))
            .is_some_and(|q| q.steps() == 0),
    }
}

/// Delay time in seconds for the current parameters and tempo (note-synced when Sync is on and a tempo is known).
pub fn delay_time_seconds(p: &[f32], bpm: f64) -> f64 {
    let mut s = delay_value(DELAY_TIME, p[DELAY_TIME]) / 1000.0;
    if delay_value(DELAY_SYNC, p[DELAY_SYNC]) > 0.5 && bpm > 0.0 {
        s = DELAY_DIVISION_BEATS[delay_value(DELAY_DIVISION, p[DELAY_DIVISION]) as usize] * 60.0
            / bpm;
    }
    s.clamp(0.0005, DELAY_MAX_SECONDS)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn switches_and_selectors_jump_continuous_parameters_glide() {
        assert!(param_glides("delay", DELAY_TIME));
        assert!(!param_glides("delay", DELAY_SYNC));
        assert!(!param_glides("delay", DELAY_DIVISION));
        assert!(!param_glides("delay", DELAY_PARAMS));
        assert!(param_glides("eq", EQ_OUTPUT));
        assert!(!param_glides("tune", yamaar_fxparams::tune::KEY));
        assert!(!param_glides("tune", yamaar_fxparams::tune::SCALE));
        assert!(param_glides("tune", yamaar_fxparams::tune::MIX));
        assert!(!param_glides("plugin", 0));
    }

    #[test]
    fn eq_ranges() {
        assert!((eq_value(0, 0.0) - 20.0).abs() < 1e-9);
        assert!((eq_value(0, 1.0) - 20000.0).abs() < 1e-6);
        assert_eq!(eq_value(1, 0.0), -18.0);
        assert_eq!(eq_value(1, 1.0), 18.0);
        assert!((eq_value(2, 0.0) - 0.3).abs() < 1e-12);
        assert!((eq_value(2, 1.0) - 10.0).abs() < 1e-9);
        assert_eq!(eq_value(EQ_OUTPUT, 0.0), -12.0);
        assert_eq!(eq_value(EQ_OUTPUT, 1.0), 12.0);
    }

    #[test]
    fn eq_defaults_are_transparent_and_documented() {
        for b in 0..EQ_BANDS {
            assert_eq!(eq_value(b * 3 + 1, eq_default(b * 3 + 1)), 0.0);
        }
        let f: Vec<f64> = (0..4).map(|b| eq_value(b * 3, eq_default(b * 3))).collect();
        for (got, want) in f.iter().zip([100.0, 400.0, 2500.0, 8000.0]) {
            assert!((got - want).abs() < 1e-6 * want);
        }
        assert!((eq_value(2, eq_default(2)) - 0.707).abs() < 1e-6);
        assert!((eq_value(5, eq_default(5)) - 1.0).abs() < 1e-5);
        assert_eq!(eq_value(EQ_OUTPUT, eq_default(EQ_OUTPUT)), 0.0);
    }

    #[test]
    fn compressor_ranges_and_defaults() {
        assert_eq!(comp_value(COMP_THRESHOLD, 0.0), -60.0);
        assert_eq!(comp_value(COMP_RATIO, 0.0), 1.0);
        assert_eq!(comp_value(COMP_RATIO, 1.0), 20.0);
        assert!((comp_value(COMP_ATTACK, 0.0) - 0.1).abs() < 1e-12);
        assert!((comp_value(COMP_RELEASE, 1.0) - 2000.0).abs() < 1e-9);
        assert_eq!(comp_value(COMP_MAKEUP, 1.0), 24.0);
        assert_eq!(comp_value(COMP_KNEE, 1.0), 12.0);
        assert!((comp_value(COMP_THRESHOLD, comp_default(0)) + 18.0).abs() < 1e-5);
        assert!((comp_value(COMP_RATIO, comp_default(1)) - 4.0).abs() < 1e-5);
        assert!((comp_value(COMP_ATTACK, comp_default(2)) - 10.0).abs() < 1e-4);
        assert!((comp_value(COMP_RELEASE, comp_default(3)) - 150.0).abs() < 1e-3);
        assert!((comp_value(COMP_KNEE, comp_default(5)) - 6.0).abs() < 1e-5);
    }

    #[test]
    fn delay_tables() {
        assert_eq!(DELAY_DIVISION_BEATS.len(), 13);
        assert_eq!(division_index(0.0), 0);
        assert_eq!(division_index(1.0), 12);
        assert_eq!(division_index(0.5), 6);
        assert!((delay_value(DELAY_TIME, delay_default(0)) - 375.0).abs() < 1e-3);
        assert!((delay_value(DELAY_TONE, delay_default(6)) - 9000.0).abs() < 1e-2);
        assert_eq!(delay_value(DELAY_FEEDBACK, 1.0), 0.95);
        // synced: 1/8 D = 0.75 beats at 120 bpm = 0.375 s
        let p = default_params("delay").unwrap();
        assert!((delay_time_seconds(&p, 120.0) - 0.375).abs() < 1e-12);
        // free running when sync is off
        let mut q = p.clone();
        q[DELAY_SYNC] = 0.0;
        assert!((delay_time_seconds(&q, 120.0) - 0.375).abs() < 1e-3);
        // clamp to the 4 s line
        q[DELAY_TIME] = 1.0;
        assert!((delay_time_seconds(&q, 120.0) - 2.0).abs() < 1e-9);
    }

    #[test]
    fn non_finite_falls_back_to_default() {
        assert_eq!(eq_value(1, f32::NAN), 0.0);
        assert!((comp_value(COMP_RATIO, f32::NAN) - 4.0).abs() < 1e-5);
    }
}
