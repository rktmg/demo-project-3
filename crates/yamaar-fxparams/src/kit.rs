//! The effects added by ADR-0022 (limiter, gate, saturator, crusher, filter, chorus, flanger, phaser, tremolo, utility): one
//! table with every parameter's name, range and default. The DSP (`yamaar_dsp::kit`), the editor and the add menus read it, so an
//! effect cannot sound at one value and show another.

/// How a normalised value 0..1 becomes a real one.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Range {
    Lin(f64, f64),
    Log(f64, f64),
    /// One of these choices.
    Pick(&'static [&'static str]),
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Unit {
    Db,
    Hz,
    Ms,
    Percent,
    /// `-1..1` shown as L / C / R.
    Pan,
    Octaves,
    Bits,
    Times,
    None,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Param {
    pub name: &'static str,
    pub range: Range,
    pub unit: Unit,
    /// Default in real units (for a choice: its index).
    pub default: f64,
}

/// What the editor draws above the knobs.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Display {
    /// Output level over input level.
    Transfer,
    /// Gain over frequency.
    Response,
    /// The modulation wave.
    Wave,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Kit {
    pub tag: &'static str,
    pub name: &'static str,
    /// The kind shown on the effect's card.
    pub kind: &'static str,
    pub display: Display,
    pub params: &'static [Param],
}

const fn p(name: &'static str, range: Range, unit: Unit, default: f64) -> Param {
    Param {
        name,
        range,
        unit,
        default,
    }
}

use Range::{Lin, Log, Pick};
use Unit::{Bits, Db, Hz, Ms, Octaves, Pan, Percent, Times};

const OFF_ON: Range = Pick(&["Off", "On"]);
const RATE: Param = p("Rate", Log(0.02, 20.0), Hz, 0.8);
const MIX_HALF: Param = p("Mix", Lin(0.0, 1.0), Percent, 0.5);
const MIX_FULL: Param = p("Mix", Lin(0.0, 1.0), Percent, 1.0);

pub mod limiter {
    pub const GAIN: usize = 0;
    pub const CEILING: usize = 1;
    pub const RELEASE: usize = 2;
}
pub mod gate {
    pub const THRESHOLD: usize = 0;
    pub const ATTACK: usize = 1;
    pub const HOLD: usize = 2;
    pub const RELEASE: usize = 3;
    pub const RANGE: usize = 4;
}
pub mod saturator {
    pub const DRIVE: usize = 0;
    pub const CURVE: usize = 1;
    pub const TONE: usize = 2;
    pub const OUTPUT: usize = 3;
    pub const MIX: usize = 4;
}
pub mod crusher {
    pub const BITS: usize = 0;
    pub const HOLD: usize = 1;
    pub const OUTPUT: usize = 2;
    pub const MIX: usize = 3;
}
pub mod filter {
    pub const TYPE: usize = 0;
    pub const CUTOFF: usize = 1;
    pub const RESONANCE: usize = 2;
    pub const LFO_RATE: usize = 3;
    pub const LFO_DEPTH: usize = 4;
    pub const MIX: usize = 5;
}
pub mod chorus {
    pub const RATE: usize = 0;
    pub const DEPTH: usize = 1;
    pub const DELAY: usize = 2;
    pub const WIDTH: usize = 3;
    pub const MIX: usize = 4;
}
pub mod flanger {
    pub const RATE: usize = 0;
    pub const DEPTH: usize = 1;
    pub const DELAY: usize = 2;
    pub const FEEDBACK: usize = 3;
    pub const MIX: usize = 4;
}
pub mod phaser {
    pub const RATE: usize = 0;
    pub const DEPTH: usize = 1;
    pub const CENTRE: usize = 2;
    pub const FEEDBACK: usize = 3;
    pub const MIX: usize = 4;
}
pub mod tremolo {
    pub const RATE: usize = 0;
    pub const DEPTH: usize = 1;
    pub const SHAPE: usize = 2;
    pub const MODE: usize = 3;
}
pub mod utility {
    pub const GAIN: usize = 0;
    pub const PAN: usize = 1;
    pub const WIDTH: usize = 2;
    pub const BASS_MONO: usize = 3;
    pub const PHASE_L: usize = 4;
    pub const PHASE_R: usize = 5;
}

pub const KITS: &[Kit] = &[
    Kit {
        tag: "limiter",
        name: "Limiter",
        kind: "Dynamics",
        display: Display::Transfer,
        params: &[
            p("Gain", Lin(0.0, 24.0), Db, 0.0),
            p("Ceiling", Lin(-12.0, 0.0), Db, -0.3),
            p("Release", Log(1.0, 1000.0), Ms, 80.0),
        ],
    },
    Kit {
        tag: "gate",
        name: "Gate",
        kind: "Dynamics",
        display: Display::Transfer,
        params: &[
            p("Threshold", Lin(-80.0, 0.0), Db, -45.0),
            p("Attack", Log(0.1, 50.0), Ms, 1.0),
            p("Hold", Log(1.0, 500.0), Ms, 40.0),
            p("Release", Log(5.0, 1000.0), Ms, 120.0),
            p("Range", Lin(-80.0, 0.0), Db, -80.0),
        ],
    },
    Kit {
        tag: "saturator",
        name: "Saturator",
        kind: "Distortion",
        display: Display::Transfer,
        params: &[
            p("Drive", Lin(0.0, 36.0), Db, 9.0),
            p(
                "Curve",
                Pick(&["Soft", "Tube", "Hard", "Fold"]),
                Unit::None,
                0.0,
            ),
            p("Tone", Log(500.0, 20000.0), Hz, 20000.0),
            p("Output", Lin(-24.0, 12.0), Db, 0.0),
            MIX_FULL,
        ],
    },
    Kit {
        tag: "crusher",
        name: "Bitcrusher",
        kind: "Distortion",
        display: Display::Transfer,
        params: &[
            p("Bits", Lin(1.0, 16.0), Bits, 8.0),
            p("Downsample", Log(1.0, 50.0), Times, 4.0),
            p("Output", Lin(-24.0, 12.0), Db, 0.0),
            MIX_FULL,
        ],
    },
    Kit {
        tag: "filter",
        name: "Auto Filter",
        kind: "Filter",
        display: Display::Response,
        params: &[
            p(
                "Type",
                Pick(&["Low-pass", "High-pass", "Band-pass", "Notch"]),
                Unit::None,
                0.0,
            ),
            p("Cutoff", Log(20.0, 20000.0), Hz, 1200.0),
            p("Resonance", Log(0.5, 12.0), Unit::None, 0.8),
            p("LFO Rate", Log(0.02, 20.0), Hz, 0.5),
            p("LFO Depth", Lin(0.0, 4.0), Octaves, 0.0),
            MIX_FULL,
        ],
    },
    Kit {
        tag: "chorus",
        name: "Chorus",
        kind: "Modulation",
        display: Display::Wave,
        params: &[
            RATE,
            p("Depth", Lin(0.0, 10.0), Ms, 3.0),
            p("Delay", Lin(5.0, 30.0), Ms, 12.0),
            p("Width", Lin(0.0, 1.0), Percent, 1.0),
            MIX_HALF,
        ],
    },
    Kit {
        tag: "flanger",
        name: "Flanger",
        kind: "Modulation",
        display: Display::Wave,
        params: &[
            p("Rate", Log(0.02, 20.0), Hz, 0.25),
            p("Depth", Lin(0.0, 5.0), Ms, 2.0),
            p("Delay", Lin(0.1, 10.0), Ms, 1.0),
            p("Feedback", Lin(-0.95, 0.95), Percent, 0.5),
            MIX_HALF,
        ],
    },
    Kit {
        tag: "phaser",
        name: "Phaser",
        kind: "Modulation",
        display: Display::Wave,
        params: &[
            p("Rate", Log(0.02, 20.0), Hz, 0.4),
            p("Depth", Lin(0.0, 3.0), Octaves, 1.5),
            p("Centre", Log(100.0, 4000.0), Hz, 800.0),
            p("Feedback", Lin(0.0, 0.9), Percent, 0.4),
            MIX_HALF,
        ],
    },
    Kit {
        tag: "tremolo",
        name: "Tremolo / Auto Pan",
        kind: "Modulation",
        display: Display::Wave,
        params: &[
            p("Rate", Log(0.02, 20.0), Hz, 4.0),
            p("Depth", Lin(0.0, 1.0), Percent, 0.7),
            p(
                "Shape",
                Pick(&["Sine", "Triangle", "Square"]),
                Unit::None,
                0.0,
            ),
            p("Mode", Pick(&["Tremolo", "Auto Pan"]), Unit::None, 0.0),
        ],
    },
    Kit {
        tag: "utility",
        name: "Utility",
        kind: "Tool",
        display: Display::Transfer,
        params: &[
            p("Gain", Lin(-48.0, 24.0), Db, 0.0),
            p("Pan", Lin(-1.0, 1.0), Pan, 0.0),
            p("Width", Lin(0.0, 2.0), Percent, 1.0),
            p("Bass Mono", Log(20.0, 500.0), Hz, 20.0),
            p("Invert L", OFF_ON, Unit::None, 0.0),
            p("Invert R", OFF_ON, Unit::None, 0.0),
        ],
    },
];

pub fn find(tag: &str) -> Option<&'static Kit> {
    KITS.iter().find(|k| k.tag == tag)
}

impl Param {
    /// The real value of normalised `n`; a value that is not a number gives the default.
    pub fn value(&self, n: f32) -> f64 {
        if !n.is_finite() {
            return self.default;
        }
        let n = f64::from(n.clamp(0.0, 1.0));
        match self.range {
            Lin(lo, hi) => lo + (hi - lo) * n,
            Log(lo, hi) => lo * (hi / lo).powf(n),
            Pick(c) => (n * (c.len() - 1) as f64).round(),
        }
    }

    /// The inverse of [`Param::value`], clamped to the range.
    pub fn normalised(&self, v: f64) -> f32 {
        let n = match self.range {
            Lin(lo, hi) => (v - lo) / (hi - lo),
            Log(lo, hi) => (v.max(lo) / lo).ln() / (hi / lo).ln(),
            Pick(c) => v / (c.len() - 1) as f64,
        };
        n.clamp(0.0, 1.0) as f32
    }

    pub fn default_normalised(&self) -> f32 {
        self.normalised(self.default)
    }

    /// Number of choices, 0 for a continuous parameter.
    pub fn steps(&self) -> usize {
        match self.range {
            Pick(c) => c.len(),
            _ => 0,
        }
    }

    pub fn text(&self, n: f32) -> String {
        let v = self.value(n);
        if let Pick(c) = self.range {
            return c[v as usize].into();
        }
        match self.unit {
            Db if v <= -79.95 => "-inf dB".into(),
            Db => format!("{:+.1} dB", if v.abs() < 0.05 { 0.0 } else { v }),
            Hz if v >= 1000.0 => format!("{:.2} kHz", v / 1000.0),
            Hz if v < 20.0 => format!("{v:.2} Hz"),
            Hz => format!("{v:.0} Hz"),
            Ms if v < 10.0 => format!("{v:.1} ms"),
            Ms => format!("{v:.0} ms"),
            Percent => format!("{:.0} %", v * 100.0),
            Pan if v.abs() < 0.005 => "C".into(),
            Pan => format!("{:.0} {}", v.abs() * 100.0, if v < 0.0 { "L" } else { "R" }),
            Octaves => format!("{v:.1} oct"),
            Bits => format!("{v:.1} bit"),
            Times => format!("{v:.1} x"),
            Unit::None => format!("{v:.2}"),
        }
    }
}

impl Kit {
    pub fn defaults(&self) -> Vec<f32> {
        self.params.iter().map(Param::default_normalised).collect()
    }

    /// The real value of parameter `i`; a parameter the project did not store has its default.
    pub fn value(&self, i: usize, params: &[f32]) -> f64 {
        let p = &self.params[i];
        params.get(i).map_or(p.default, |n| p.value(*n))
    }
}

/// The saturator's curve `kind` (its "Curve" choice) for a driven sample: odd-symmetric except the Tube, all within -1..1.
pub fn saturate(kind: usize, x: f64) -> f64 {
    match kind {
        1 => {
            // a biased tanh, brought back to 0 at rest: even harmonics
            let bias = 0.3f64;
            ((x + bias).tanh() - bias.tanh()) / (1.0 + bias.tanh())
        }
        2 => x.clamp(-1.0, 1.0),
        3 => {
            // a triangle fold: beyond full scale the wave turns back
            let t = (x + 1.0).rem_euclid(4.0);
            if t < 2.0 {
                t - 1.0
            } else {
                3.0 - t
            }
        }
        _ => x.tanh(),
    }
}

/// The modulation wave of `shape` (Sine, Triangle, Square) at `phase` 0..1, as -1..1.
pub fn lfo(shape: usize, phase: f64) -> f64 {
    match shape {
        1 => 1.0 - 4.0 * (phase - 0.5).abs(),
        2 if phase < 0.5 => 1.0,
        2 => -1.0,
        _ => (phase * std::f64::consts::TAU).sin(),
    }
}

/// The level a steady input of `x` (0..1) leaves the effect with: what the Transfer display draws.
pub fn transfer(kit: &Kit, params: &[f32], x: f64) -> f64 {
    let v = |i| kit.value(i, params);
    let lin = |db: f64| 10f64.powf(db / 20.0);
    match kit.tag {
        "limiter" => (x * lin(v(limiter::GAIN))).min(lin(v(limiter::CEILING))),
        "gate" if x < lin(v(gate::THRESHOLD)) => x * lin(v(gate::RANGE)),
        "saturator" => {
            let wet = saturate(v(saturator::CURVE) as usize, x * lin(v(saturator::DRIVE)))
                * lin(v(saturator::OUTPUT));
            let m = v(saturator::MIX);
            (x * (1.0 - m) + wet * m).abs()
        }
        "crusher" => {
            let m = v(crusher::MIX);
            let wet = quantise(x, v(crusher::BITS)) * lin(v(crusher::OUTPUT));
            x * (1.0 - m) + wet * m
        }
        "utility" => x * lin(v(utility::GAIN)),
        _ => x,
    }
}

/// Rounds a sample to a word of `bits` bits.
pub fn quantise(x: f64, bits: f64) -> f64 {
    let steps = 2f64.powf(bits - 1.0);
    (x * steps).round() / steps
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_parameter_maps_there_and_back_and_shows_its_default() {
        for k in KITS {
            assert!(find(k.tag) == Some(k) && !k.params.is_empty() && k.params.len() <= 7);
            for q in k.params {
                let n = q.default_normalised();
                assert!((0.0..=1.0).contains(&n), "{} {}", k.tag, q.name);
                let back = q.value(n);
                let near = (back - q.default).abs() <= 1e-4 * q.default.abs().max(1.0);
                assert!(near, "{} {}: {back}", k.tag, q.name);
                assert_eq!(q.value(f32::NAN), q.default);
                for n in [0.0, 0.3, 1.0] {
                    assert!(!q.text(n).is_empty() && q.value(n).is_finite());
                }
            }
        }
    }

    #[test]
    fn the_saturation_curves_stay_in_range_and_rest_at_zero() {
        for kind in 0..4 {
            assert!(saturate(kind, 0.0).abs() < 1e-12);
            for i in -400..=400 {
                let y = saturate(kind, f64::from(i) / 10.0);
                assert!((-1.0 - 1e-9..=1.0 + 1e-9).contains(&y), "{kind}: {y}");
            }
        }
    }
}
