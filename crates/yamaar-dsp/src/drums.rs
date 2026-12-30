//! Built-in drum voices of the Channel Rack (Kick, Snare, Clap, Closed Hat, Open Hat).
//! Each voice is synthesised once per sample rate into a mono buffer; the result is a pure function of the rate, so live
//! playback and an export are identical. The voices are YamAarStudio's own design (documented character only: kick = a
//! sine that falls in pitch, snare = tone + noise, clap = short noise bursts, hats = bright noise + metallic partials).

use std::f64::consts::TAU;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Drum {
    Kick,
    Snare,
    Clap,
    ClosedHat,
    OpenHat,
}

pub const ALL: [Drum; 5] = [
    Drum::Kick,
    Drum::Snare,
    Drum::Clap,
    Drum::ClosedHat,
    Drum::OpenHat,
];

impl Drum {
    /// Channel `source` string of the project file.
    pub fn from_source(s: &str) -> Option<Drum> {
        Some(match s {
            "kick" => Drum::Kick,
            "snare" => Drum::Snare,
            "clap" => Drum::Clap,
            "closedhat" => Drum::ClosedHat,
            "openhat" => Drum::OpenHat,
            _ => return None,
        })
    }

    pub fn index(self) -> usize {
        self as usize
    }

    pub fn seconds(self) -> f64 {
        match self {
            Drum::Kick => 0.5,
            Drum::Snare => 0.32,
            Drum::Clap => 0.32,
            Drum::ClosedHat => 0.1,
            Drum::OpenHat => 0.5,
        }
    }
}

struct Noise(u32);
impl Noise {
    fn next(&mut self) -> f64 {
        // xorshift32 -> -1..1
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 17;
        self.0 ^= self.0 << 5;
        self.0 as f64 / 2147483647.5 - 1.0
    }
}

/// One-pole high-pass.
struct Hp {
    a: f64,
    x1: f64,
    y1: f64,
}
impl Hp {
    fn new(cutoff: f64, rate: f64) -> Hp {
        Hp {
            a: (-TAU * cutoff / rate).exp(),
            x1: 0.0,
            y1: 0.0,
        }
    }
    fn run(&mut self, x: f64) -> f64 {
        let y = self.a * (self.y1 + x - self.x1);
        self.x1 = x;
        self.y1 = y;
        y
    }
}

/// One-pole low-pass.
struct Lp {
    a: f64,
    y: f64,
}
impl Lp {
    fn new(cutoff: f64, rate: f64) -> Lp {
        Lp {
            a: 1.0 - (-TAU * cutoff / rate).exp(),
            y: 0.0,
        }
    }
    fn run(&mut self, x: f64) -> f64 {
        self.y += self.a * (x - self.y);
        self.y
    }
}

/// The voice as mono samples at `rate`, peak-normalised to 0.9 and ending at exactly zero. Empty for an unusable rate.
pub fn render(drum: Drum, rate: f64) -> Vec<f32> {
    if !(8000.0..=768000.0).contains(&rate) {
        return Vec::new();
    }
    let n = (drum.seconds() * rate).ceil() as usize;
    let mut out = vec![0.0f64; n];
    let mut noise = Noise(0x2545f491);
    let (mut hp_hi, mut hp_mid, mut lp_mid, mut lp_clap) = (
        Hp::new(6000.0, rate),
        Hp::new(1800.0, rate),
        Lp::new(9000.0, rate),
        Lp::new(3200.0, rate),
    );
    let mut hp_clap = Hp::new(900.0, rate);
    let (mut phase, mut p2) = (0.0f64, 0.0f64);
    let metal = [2.0, 3.0, 4.16, 5.43, 6.79, 8.21];
    let mut mp = [0.0f64; 6];
    for (i, o) in out.iter_mut().enumerate() {
        let t = i as f64 / rate;
        let nz = noise.next();
        *o = match drum {
            Drum::Kick => {
                let f = 45.0 + 105.0 * (-t / 0.035).exp();
                phase += TAU * f / rate;
                let body = phase.sin() * (-t * 8.5).exp();
                let click = nz * (-t * 450.0).exp() * 0.2;
                body + click
            }
            Drum::Snare => {
                phase += TAU * 185.0 / rate;
                p2 += TAU * 330.0 / rate;
                let tone = (phase.sin() * 0.6 + p2.sin() * 0.25) * (-t * 26.0).exp();
                let rattle = lp_mid.run(hp_mid.run(nz)) * (-t * 15.0).exp();
                tone * 0.55 + rattle * 0.8
            }
            Drum::Clap => {
                let mut env = 0.0f64;
                for s in [0.0, 0.009, 0.019, 0.030] {
                    if t >= s {
                        env = env.max((-(t - s) * 220.0).exp());
                    }
                }
                if t >= 0.030 {
                    env = env.max(0.55 * (-(t - 0.030) * 16.0).exp());
                }
                lp_clap.run(hp_clap.run(nz)) * env * 2.2
            }
            Drum::ClosedHat | Drum::OpenHat => {
                let mut m = 0.0;
                for (k, r) in metal.iter().enumerate() {
                    mp[k] += TAU * 40.0 * r * 14.0 / rate; // partials near 1.1 - 4.6 kHz
                    m += if mp[k].sin() >= 0.0 { 1.0 } else { -1.0 };
                }
                let bright = hp_hi.run(nz * 0.7 + m * 0.08);
                let decay = if drum == Drum::ClosedHat { 62.0 } else { 7.5 };
                bright * (-t * decay).exp()
            }
        };
        let attack = ((i as f64) / (0.0012 * rate)).min(1.0);
        let tail = (((n - 1 - i) as f64) / (0.004 * rate)).min(1.0);
        *o *= attack * tail;
    }
    let peak = out.iter().fold(0.0f64, |m, v| m.max(v.abs())).max(1e-9);
    out.iter().map(|v| (v / peak * 0.9) as f32).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn voices_are_deterministic_bounded_and_distinct() {
        let mut energy = Vec::new();
        for d in ALL {
            let a = render(d, 48000.0);
            assert_eq!(a, render(d, 48000.0), "{d:?} is deterministic");
            assert_eq!(a.len(), (d.seconds() * 48000.0).ceil() as usize);
            assert!(a.iter().all(|v| v.abs() <= 0.9001));
            assert!(a.last().unwrap().abs() < 1e-6, "{d:?} ends at zero");
            energy.push(a.iter().map(|v| (*v as f64).powi(2)).sum::<f64>());
        }
        assert!(energy.iter().all(|e| *e > 1.0));
        // a closed hat is much shorter than an open hat
        assert!(energy[3] < energy[4] * 0.5);
        assert!(render(Drum::Kick, 100.0).is_empty());
    }

    #[test]
    fn kick_is_low_and_hat_is_bright() {
        let zero_crossings = |v: &[f32]| {
            v.windows(2)
                .filter(|w| (w[0] < 0.0) != (w[1] < 0.0))
                .count() as f64
        };
        let kick = render(Drum::Kick, 48000.0);
        let hat = render(Drum::ClosedHat, 48000.0);
        let kick_rate = zero_crossings(&kick[..4800]) / 0.1 / 2.0;
        let hat_rate = zero_crossings(&hat) / 0.1 / 2.0;
        assert!(kick_rate < 200.0, "{kick_rate}");
        assert!(hat_rate > 1500.0, "{hat_rate}");
    }

    #[test]
    fn sources_map_to_voices() {
        assert_eq!(Drum::from_source("openhat"), Some(Drum::OpenHat));
        assert_eq!(Drum::from_source("synth"), None);
    }
}
