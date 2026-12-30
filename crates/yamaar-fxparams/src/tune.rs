//! YamAar Tune (automatic vocal pitch correction): parameter table, value mapping, display text, scales, modes,
//! presets and the preset text format. Normalised 0..1 values are what projects store (16 parameters).

pub const KEY: usize = 0;
pub const SCALE: usize = 1;
pub const MODE: usize = 2;
pub const SPEED: usize = 3;
pub const HUMANIZE: usize = 4;
pub const FLEX: usize = 5;
pub const FORMANT: usize = 6;
pub const FORMANT_PRESERVE: usize = 7;
pub const MIX: usize = 8;
pub const INPUT_GAIN: usize = 9;
pub const OUTPUT_GAIN: usize = 10;
pub const TRACKING: usize = 11;
pub const LOW_LATENCY: usize = 12;
pub const AMOUNT: usize = 13;
pub const NOTE_BYPASS: usize = 14;
pub const NATURALIZE: usize = 15;
pub const COUNT: usize = 16;

pub const MODE_COUNT: usize = 3;
pub const NORMAL_MIN_HZ: f64 = 70.0;
pub const LOW_LATENCY_MIN_HZ: f64 = 140.0;
pub const MAX_HZ: f64 = 1100.0;
const LATENCY_PERIODS: f64 = 2.7;

const NAMES: [&str; COUNT] = [
    "Key",
    "Scale",
    "Mode",
    "Retune Speed",
    "Humanize",
    "Flex-Tune",
    "Formant",
    "Formant Preserve",
    "Mix",
    "Input Gain",
    "Output Gain",
    "Tracking",
    "Low Latency",
    "Amount",
    "Note Bypass",
    "Naturalize",
];

/// The scales offered (index = value of the Scale parameter) with their semitone intervals above the key.
pub const SCALES: [(&str, &[i32]); 15] = [
    ("Major", &[0, 2, 4, 5, 7, 9, 11]),
    ("Natural Minor", &[0, 2, 3, 5, 7, 8, 10]),
    ("Harmonic Minor", &[0, 2, 3, 5, 7, 8, 11]),
    ("Melodic Minor", &[0, 2, 3, 5, 7, 9, 11]),
    ("Major Pentatonic", &[0, 2, 4, 7, 9]),
    ("Minor Pentatonic", &[0, 3, 5, 7, 10]),
    ("Blues", &[0, 3, 5, 6, 7, 10]),
    ("Dorian", &[0, 2, 3, 5, 7, 9, 10]),
    ("Phrygian", &[0, 1, 3, 5, 7, 8, 10]),
    ("Lydian", &[0, 2, 4, 6, 7, 9, 11]),
    ("Mixolydian", &[0, 2, 4, 5, 7, 9, 10]),
    ("Locrian", &[0, 1, 3, 5, 6, 8, 10]),
    ("Whole Tone", &[0, 2, 4, 6, 8, 10]),
    ("Diminished", &[0, 2, 3, 5, 6, 8, 9, 11]),
    ("Chromatic", &[0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11]),
];

pub fn param_name(i: usize) -> &'static str {
    NAMES.get(i).copied().unwrap_or("")
}

pub fn mode_name(m: usize) -> &'static str {
    ["Natural", "Modern", "Hard Tune"][m.min(MODE_COUNT - 1)]
}

pub fn scale_name(i: usize) -> &'static str {
    SCALES[i.min(SCALES.len() - 1)].0
}

/// Number of discrete values (0 = continuous).
pub fn param_steps(i: usize) -> usize {
    match i {
        KEY => 12,
        SCALE => SCALES.len(),
        MODE => MODE_COUNT,
        FORMANT_PRESERVE | LOW_LATENCY => 2,
        NOTE_BYPASS => 4096,
        _ => 0,
    }
}

pub fn param_is_toggle(i: usize) -> bool {
    i == FORMANT_PRESERVE || i == LOW_LATENCY
}

fn c01(v: f32) -> f32 {
    if v.is_finite() {
        v.clamp(0.0, 1.0)
    } else {
        0.0
    }
}

fn step_index(n: f32, steps: usize) -> usize {
    ((c01(n) * (steps - 1) as f32).round() as usize).min(steps - 1)
}

fn step_norm(index: usize, steps: usize) -> f32 {
    if steps > 1 {
        index.min(steps - 1) as f32 / (steps - 1) as f32
    } else {
        0.0
    }
}

pub fn param_default(i: usize) -> f32 {
    match i {
        KEY => step_norm(0, 12),
        SCALE => step_norm(0, SCALES.len()),
        MODE => step_norm(1, MODE_COUNT),
        SPEED => param_normalised(SPEED, 20.0),
        HUMANIZE => 0.30,
        FLEX => 0.40,
        FORMANT => 0.5,
        FORMANT_PRESERVE => 1.0,
        MIX => 1.0,
        INPUT_GAIN => 0.5,
        OUTPUT_GAIN => param_normalised(OUTPUT_GAIN, 0.0),
        TRACKING => 0.5,
        LOW_LATENCY => 0.0,
        AMOUNT => 1.0,
        NATURALIZE => 0.5,
        _ => 0.0,
    }
}

pub fn default_params() -> Vec<f32> {
    (0..COUNT).map(param_default).collect()
}

/// Real value in the parameter's units: key 0..11, scale / mode index, ms, %, semitones, dB, note mask.
pub fn param_value(i: usize, n: f32) -> f64 {
    let n = if n.is_finite() {
        c01(n)
    } else {
        param_default(i)
    };
    let nd = n as f64;
    match i {
        KEY | SCALE | MODE | NOTE_BYPASS => step_index(n, param_steps(i)) as f64,
        FORMANT_PRESERVE | LOW_LATENCY => (n >= 0.5) as u8 as f64,
        SPEED => 400.0 * nd * nd,
        HUMANIZE | FLEX | MIX | TRACKING | AMOUNT | NATURALIZE => 100.0 * nd,
        FORMANT => -6.0 + 12.0 * nd,
        INPUT_GAIN => -24.0 + 48.0 * nd,
        OUTPUT_GAIN => -24.0 + 36.0 * nd,
        _ => nd,
    }
}

pub fn param_normalised(i: usize, v: f64) -> f32 {
    if !v.is_finite() {
        return param_default(i);
    }
    match i {
        KEY | SCALE | MODE | NOTE_BYPASS => step_norm(v.round().max(0.0) as usize, param_steps(i)),
        FORMANT_PRESERVE | LOW_LATENCY => (v >= 0.5) as u8 as f32,
        SPEED => c01((v.clamp(0.0, 400.0) / 400.0).sqrt() as f32),
        HUMANIZE | FLEX | MIX | TRACKING | AMOUNT | NATURALIZE => c01((v / 100.0) as f32),
        FORMANT => c01(((v + 6.0) / 12.0) as f32),
        INPUT_GAIN => c01(((v + 24.0) / 48.0) as f32),
        OUTPUT_GAIN => c01(((v + 24.0) / 36.0) as f32),
        _ => c01(v as f32),
    }
}

pub fn pitch_class_name(pc: i32, flats: bool) -> &'static str {
    const SHARP: [&str; 12] = [
        "C", "C#", "D", "D#", "E", "F", "F#", "G", "G#", "A", "A#", "B",
    ];
    const FLAT: [&str; 12] = [
        "C", "Db", "D", "Eb", "E", "F", "Gb", "G", "Ab", "A", "Bb", "B",
    ];
    let pc = pc.rem_euclid(12) as usize;
    if flats {
        FLAT[pc]
    } else {
        SHARP[pc]
    }
}

/// Whether a key / scale is usually written with flats (F major, Bb, Eb ... and the flat minor keys).
pub fn key_uses_flats(key: usize, scale: usize) -> bool {
    let minor = matches!(scale, 1 | 2 | 3 | 5 | 8 | 11);
    let tonic = if minor { (key + 3) % 12 } else { key % 12 }; // relative major
    matches!(tonic, 1 | 3 | 5 | 8 | 10)
}

/// 12 bits: which pitch classes of key / scale are target notes (bit 0 = C).
pub fn scale_mask(key: usize, scale: usize) -> u32 {
    let mut m = 0;
    for s in SCALES[scale.min(SCALES.len() - 1)].1 {
        m |= 1u32 << ((key as i32 + s).rem_euclid(12));
    }
    m
}

pub fn format_param(i: usize, n: f32) -> String {
    let v = param_value(i, n);
    match i {
        KEY => pitch_class_name(v as i32, false).to_string(),
        SCALE => scale_name(v as usize).to_string(),
        MODE => mode_name(v as usize).to_string(),
        FORMANT_PRESERVE | LOW_LATENCY => (if v >= 0.5 { "On" } else { "Off" }).to_string(),
        SPEED => {
            if v < 0.5 {
                "0 ms (Hard)".into()
            } else {
                format!("{:.0} ms", v)
            }
        }
        FORMANT => {
            if v.abs() < 0.05 {
                "0 st".into()
            } else {
                format!("{:+.1} st", v)
            }
        }
        INPUT_GAIN | OUTPUT_GAIN => format!("{:+.1} dB", v),
        NOTE_BYPASS => {
            let mask = v as u32;
            if mask == 0 {
                "none".into()
            } else {
                (0..12)
                    .filter(|pc| mask & (1 << pc) != 0)
                    .map(|pc| pitch_class_name(pc, false))
                    .collect::<Vec<_>>()
                    .join(" ")
            }
        }
        _ => format!("{:.0} %", v),
    }
}

/// Latency in frames reported to the engine.
pub fn latency_for(sample_rate: f64, low_latency: bool) -> usize {
    let sr = if sample_rate > 0.0 {
        sample_rate
    } else {
        48000.0
    };
    (LATENCY_PERIODS * sr
        / if low_latency {
            LOW_LATENCY_MIN_HZ
        } else {
            NORMAL_MIN_HZ
        })
    .ceil() as usize
        + 2
}

/// The values a mode button sets (speed ms, humanize %, flex %, naturalize %); the other parameters stay.
pub fn apply_mode(p: &mut [f32], mode: usize) {
    let mode = mode.min(MODE_COUNT - 1);
    const MODES: [(f64, f64, f64, f64); 3] = [
        (80.0, 50.0, 40.0, 70.0),
        (20.0, 25.0, 15.0, 40.0),
        (0.0, 0.0, 0.0, 0.0),
    ];
    let m = MODES[mode];
    p[MODE] = step_norm(mode, MODE_COUNT);
    p[SPEED] = param_normalised(SPEED, m.0);
    p[HUMANIZE] = param_normalised(HUMANIZE, m.1);
    p[FLEX] = param_normalised(FLEX, m.2);
    p[NATURALIZE] = param_normalised(NATURALIZE, m.3);
}

#[derive(Clone, Debug, PartialEq)]
pub struct Preset {
    pub name: String,
    pub values: Vec<f32>,
}

pub fn built_in_presets() -> Vec<Preset> {
    // (name, mode, speed ms, humanize %, flex %, naturalize %, amount %, formant st, preserve)
    let rows: [(&str, usize, f64, f64, f64, f64, f64, f64, bool); 8] = [
        ("Natural Vocal", 0, 90.0, 50.0, 40.0, 70.0, 100.0, 0.0, true),
        (
            "Soft Correction",
            0,
            150.0,
            60.0,
            60.0,
            80.0,
            70.0,
            0.0,
            true,
        ),
        ("Pop Vocal", 1, 30.0, 30.0, 20.0, 40.0, 100.0, 0.0, true),
        ("Rap Vocal", 1, 15.0, 10.0, 10.0, 20.0, 100.0, 0.0, true),
        ("Modern Tune", 1, 8.0, 10.0, 0.0, 10.0, 100.0, 0.0, true),
        ("Hard Tune", 2, 0.0, 0.0, 0.0, 0.0, 100.0, 0.0, true),
        ("Robot Effect", 2, 0.0, 0.0, 0.0, 0.0, 100.0, -2.0, true),
        ("Custom", 1, 20.0, 30.0, 40.0, 50.0, 100.0, 0.0, true),
    ];
    rows.iter()
        .map(
            |(name, mode, speed, hum, flex, nat, amount, formant, preserve)| {
                let mut v = default_params();
                v[MODE] = step_norm(*mode, MODE_COUNT);
                v[SPEED] = param_normalised(SPEED, *speed);
                v[HUMANIZE] = param_normalised(HUMANIZE, *hum);
                v[FLEX] = param_normalised(FLEX, *flex);
                v[NATURALIZE] = param_normalised(NATURALIZE, *nat);
                v[AMOUNT] = param_normalised(AMOUNT, *amount);
                v[FORMANT] = param_normalised(FORMANT, *formant);
                v[FORMANT_PRESERVE] = *preserve as u8 as f32;
                Preset {
                    name: (*name).to_string(),
                    values: v,
                }
            },
        )
        .collect()
}

pub fn preset_to_text(p: &Preset) -> String {
    let mut s = String::from("YamAarTunePreset 1\n");
    s += &format!("name={}\n", p.name.replace(['\n', '\r'], " "));
    for i in 0..COUNT {
        s += &format!(
            "{}={:.6}\n",
            NAMES[i],
            c01(p.values.get(i).copied().unwrap_or(0.0))
        );
    }
    s
}

/// `None` for anything that is not a YamAar Tune preset. Missing parameters keep their defaults.
pub fn preset_from_text(text: &str) -> Option<Preset> {
    let mut lines = text.lines();
    if !lines.next()?.starts_with("YamAarTunePreset") {
        return None;
    }
    let mut p = Preset {
        name: String::new(),
        values: default_params(),
    };
    for l in lines {
        let Some((k, v)) = l.split_once('=') else {
            continue;
        };
        if k == "name" {
            p.name = v.trim().to_string();
        } else if let Some(i) = NAMES.iter().position(|n| *n == k) {
            if let Ok(x) = v.trim().parse::<f32>() {
                if x.is_finite() {
                    p.values[i] = c01(x);
                }
            }
        }
    }
    Some(p)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn defaults_and_value_maps() {
        let d = default_params();
        assert_eq!(d.len(), COUNT);
        assert_eq!(format_param(SPEED, d[SPEED]), "20 ms");
        assert_eq!(format_param(MODE, d[MODE]), "Modern");
        assert_eq!(format_param(OUTPUT_GAIN, d[OUTPUT_GAIN]), "+0.0 dB");
        assert_eq!(format_param(INPUT_GAIN, 1.0), "+24.0 dB");
        assert_eq!(format_param(FORMANT, 0.5), "0 st");
        assert_eq!(format_param(SPEED, 0.0), "0 ms (Hard)");
        assert!((param_value(SPEED, 1.0) - 400.0).abs() < 1e-9);
        for i in 0..COUNT {
            let v = param_value(i, param_default(i));
            assert!(
                (param_normalised(i, v) - param_default(i)).abs() < 1e-5,
                "{}",
                param_name(i)
            );
        }
        assert_eq!(param_value(KEY, 1.0), 11.0);
        assert_eq!(
            param_value(NOTE_BYPASS, param_normalised(NOTE_BYPASS, 0b101.into())),
            5.0
        );
    }

    #[test]
    fn scales_keys_and_masks() {
        assert_eq!(scale_mask(0, 0), 0b1010_1011_0101);
        assert_eq!(
            scale_mask(9, 1),
            0b1010_1011_0101,
            "A minor = the notes of C major"
        );
        assert_eq!(scale_mask(3, 14), 0xfff);
        assert!(key_uses_flats(5, 0) && !key_uses_flats(7, 0) && key_uses_flats(2, 1));
        assert_eq!(pitch_class_name(1, true), "Db");
    }

    #[test]
    fn modes_presets_and_text_round_trip() {
        let mut p = default_params();
        apply_mode(&mut p, 2);
        assert_eq!(format_param(SPEED, p[SPEED]), "0 ms (Hard)");
        assert_eq!(format_param(MODE, p[MODE]), "Hard Tune");
        let presets = built_in_presets();
        assert_eq!(presets.len(), 8);
        assert_eq!(presets[6].name, "Robot Effect");
        assert_eq!(format_param(FORMANT, presets[6].values[FORMANT]), "-2.0 st");
        for pr in &presets {
            let back = preset_from_text(&preset_to_text(pr)).unwrap();
            assert_eq!(back.name, pr.name);
            for i in 0..COUNT {
                assert!((back.values[i] - pr.values[i]).abs() < 1e-5);
            }
        }
        assert!(preset_from_text("hello").is_none());
    }

    #[test]
    fn latency_matches_the_documented_figures() {
        let normal = latency_for(48000.0, false) as f64 / 48.0;
        let low = latency_for(48000.0, true) as f64 / 48.0;
        assert!((normal - 39.0).abs() < 1.0, "{normal}");
        assert!((low - 19.0).abs() < 1.0, "{low}");
    }
}
