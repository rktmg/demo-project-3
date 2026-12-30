//! Hosted plug-ins through edits while the live engine plays: two of them changing places, one removed, replaced or
//! bypassed while it rings. The plug-ins are small fakes (a saturator, a filter, a feedback echo), one instance for every
//! renderer as the live provider has it; the signals are synthetic. The limits asserted are what was measured plus a
//! margin: they catch regressions and do not say that nothing is heard. Nothing here replaces listening, and no
//! third-party plug-in is involved.
//!
//! `cargo test --release -p yamaar-tests --test hosted_transition -- --nocapture` prints the tables.

mod common;

use common::*;
use std::collections::VecDeque;
use std::f64::consts::TAU;
use std::sync::{Arc, Mutex};
use yamaar_audio_io::{AudioCallback, Command, LiveEngine};
use yamaar_engine::hosted::{HostBlock, HostedFx, HostedRequest, PluginProvider};
use yamaar_engine::{MemorySources, RenderSettings, Renderer};
use yamaar_model::{Effect, EffectKind, Project};

const BLOCK: usize = 64;
const RATES: [u32; 4] = [44100, 48000, 88200, 96000];
/// The fake effects, by effect id.
const DRIVE: i64 = 11;
const FILTER: i64 = 12;
const ECHO: i64 = 13;
/// A second echo of another delay time, to replace the first with.
const OTHER_ECHO: i64 = 14;
/// A plain gain of -12 dB: a plug-in with no memory.
const GAIN: i64 = 15;
/// The drive and the gain behind a pipeline of [`PIPE`] frames, as a plug-in in a worker process is: what comes out was
/// made from what went in that long ago, and it says so as latency.
const PIPED_DRIVE: i64 = 16;
const PIPED_GAIN: i64 = 17;
const PIPE: usize = 512;
/// Two small reverbs (four combs and an all-pass, of different lengths) and a compressor with a slow release.
const REVERB: i64 = 18;
const OTHER_REVERB: i64 = 19;
const COMP: i64 = 20;

fn noise(k: usize) -> f64 {
    let mut x = (k as u32).wrapping_mul(2_654_435_761) ^ 0x5bd1_e995;
    x ^= x >> 15;
    x = x.wrapping_mul(0x2c1b_3c6d);
    x ^= x >> 13;
    f64::from(x >> 8) / 8_388_608.0 - 1.0
}

/// One second of each kind of material at `rate`.
fn material(rate: f64) -> Vec<(&'static str, Vec<f32>)> {
    let n = rate as usize;
    let make = |f: &mut dyn FnMut(usize, f64) -> f64| -> Vec<f32> {
        (0..n).map(|k| f(k, k as f64 / rate) as f32).collect()
    };
    // a hit every 125 ms
    let beat = |t: f64| t % 0.125;
    let mut phase = 0.0;
    let kick = make(&mut |_, t| {
        let b = beat(t);
        phase += TAU * (45.0 + 110.0 * (-b * 40.0).exp()) / rate;
        0.6 * phase.sin() * (-b * 18.0).exp()
    });
    let snare = make(&mut |k, t| {
        let b = beat(t);
        (0.35 * noise(k) + 0.25 * (TAU * 190.0 * t).sin()) * (-b * 35.0).exp()
    });
    let mut last = 0.0;
    let cymbal = make(&mut |k, t| {
        let x = noise(k);
        let high = x - last;
        last = x;
        0.2 * high * (-beat(t) * 8.0).exp()
    });
    let synth = make(&mut |_, t| {
        (1..=20)
            .map(|h| {
                let h = f64::from(h);
                (TAU * 220.0 * h * t).sin() / h + (TAU * 221.3 * h * t).sin() / h
            })
            .sum::<f64>()
            * 0.12
    });
    let mut phase = 0.0;
    let vocal = make(&mut |k, t| {
        phase += TAU * 160.0 * (1.0 + 0.02 * (TAU * 5.5 * t).sin()) / rate;
        let formant = |f: f64, at: f64| (-((f - at) / 120.0).powi(2)).exp();
        let voiced: f64 = (1..=24)
            .map(|h| {
                let f = 160.0 * f64::from(h);
                let gain = formant(f, 700.0) + 0.6 * formant(f, 1200.0) + 0.3 * formant(f, 2600.0);
                (gain + 0.02) * (phase * f64::from(h)).sin()
            })
            .sum();
        0.2 * voiced + 0.004 * noise(k)
    });
    let mut low = 0.0;
    let reverb_tail = make(&mut |k, t| {
        low += 0.3 * (noise(k) - low);
        0.5 * low * (-(t % 0.5) * 6.0).exp()
    });
    let delay_tail = make(&mut |_, t| {
        let echo = (t / 0.09).floor();
        let b = t - echo * 0.09;
        0.5 * 0.7f64.powf(echo % 6.0) * (TAU * 330.0 * b).sin() * (-b * 60.0).exp()
    });
    let bass = make(&mut |_, t| 0.4 * (TAU * 41.2 * t).sin() + 0.2 * (TAU * 82.4 * t).sin());
    vec![
        ("kick", kick),
        ("snare", snare),
        ("cymbal", cymbal),
        ("synth", synth),
        ("vocal", vocal),
        ("reverb tail", reverb_tail),
        ("delay tail", delay_tail),
        ("bass", bass),
        // a single sample every 125 ms
        (
            "impulse",
            make(&mut |k, _| {
                if k % (rate as usize / 8) == 0 {
                    0.8
                } else {
                    0.0
                }
            }),
        ),
        ("sine", make(&mut |_, t| 0.4 * (TAU * 997.0 * t).sin())),
        ("noise", make(&mut |k, _| 0.2 * noise(k))),
    ]
}

/// The state of one running fake plug-in.
enum Kind {
    Drive,
    /// Its one parameter (id 1) is the gain, so it can be automated.
    Gain(f32),
    Reverb {
        combs: Vec<[VecDeque<f32>; 2]>,
        all: [VecDeque<f32>; 2],
    },
    Comp {
        env: [f32; 2],
        release: f32,
    },
    Piped {
        inner: Box<Kind>,
        line: [VecDeque<f32>; 2],
    },
    Filter {
        z: [f32; 2],
        k: f32,
    },
    Echo {
        line: [VecDeque<f32>; 2],
        feedback: f32,
    },
}

impl Kind {
    fn new(id: i64, rate: u32) -> Kind {
        let echo = |seconds: f64, feedback| {
            let line = vec![0.0; (seconds * f64::from(rate)) as usize];
            Kind::Echo {
                line: [line.clone().into(), line.into()],
                feedback,
            }
        };
        let piped = |inner: i64| {
            let line = VecDeque::from(vec![0.0; PIPE]);
            Kind::Piped {
                inner: Box::new(Kind::new(inner, rate)),
                line: [line.clone(), line],
            }
        };
        match id {
            PIPED_DRIVE => piped(DRIVE),
            PIPED_GAIN => piped(GAIN),
            DRIVE => Kind::Drive,
            GAIN => Kind::Gain(0.25),
            REVERB | OTHER_REVERB => {
                let scale = if id == REVERB { 1.0 } else { 1.31 };
                let pair = |seconds: f64| -> [VecDeque<f32>; 2] {
                    let n = (seconds * scale * f64::from(rate)) as usize;
                    [vec![0.0; n].into(), vec![0.0; n].into()]
                };
                Kind::Reverb {
                    combs: [0.0297, 0.0371, 0.0411, 0.0437].map(pair).into(),
                    all: pair(0.005),
                }
            }
            COMP => Kind::Comp {
                env: [0.0; 2],
                release: (-1.0 / (0.12 * f64::from(rate))).exp() as f32,
            },
            FILTER => Kind::Filter {
                z: [0.0; 2],
                k: (1.0 - (-TAU * 1500.0 / f64::from(rate)).exp()) as f32,
            },
            ECHO => echo(0.09, 0.6),
            _ => echo(0.13, 0.4),
        }
    }

    fn sample(&mut self, channel: usize, x: f32) -> f32 {
        match self {
            Kind::Drive => (4.0 * x).tanh() * 0.5,
            Kind::Gain(g) => *g * x,
            Kind::Reverb { combs, all } => {
                let mut wet = 0.0;
                for c in combs.iter_mut() {
                    let y = c[channel].pop_front().unwrap_or(0.0);
                    c[channel].push_back(x + y * 0.77);
                    wet += y * 0.25;
                }
                let late = all[channel].pop_front().unwrap_or(0.0);
                let into = wet + late * 0.5;
                all[channel].push_back(into);
                x + (late - into * 0.5) * 0.6
            }
            Kind::Comp { env, release } => {
                env[channel] = x.abs().max(env[channel] * *release);
                x * (0.2 / env[channel].max(0.2)).sqrt()
            }
            Kind::Piped { inner, line } => {
                line[channel].push_back(inner.sample(channel, x));
                line[channel].pop_front().unwrap_or(0.0)
            }
            Kind::Filter { z, k } => {
                z[channel] += *k * (x - z[channel]);
                z[channel]
            }
            Kind::Echo { line, feedback } => {
                let wet = line[channel].pop_front().unwrap_or(0.0);
                line[channel].push_back(x + wet * *feedback);
                x + wet * 0.5
            }
        }
    }
}

struct Fake(Arc<Mutex<Kind>>);

impl HostedFx for Fake {
    fn process_hosted(&mut self, l: &mut [f32], r: &mut [f32], block: &HostBlock) {
        let mut kind = self.0.lock().unwrap();
        if let Kind::Gain(g) = &mut *kind {
            if let Some(p) = block.params.iter().rfind(|p| p.id == 1) {
                *g = p.value as f32;
            }
        }
        for (channel, side) in [l, r].into_iter().enumerate() {
            for x in side.iter_mut() {
                *x = kind.sample(channel, *x);
            }
        }
    }
    fn latency_frames(&self) -> u32 {
        match *self.0.lock().unwrap() {
            Kind::Piped { .. } => PIPE as u32,
            _ => 0,
        }
    }
    fn tail_frames(&self) -> u32 {
        0
    }
    fn keeps_tail(&self) -> bool {
        true
    }
    fn reset(&mut self) {}
    fn is_instrument(&self) -> bool {
        false
    }
    fn instance_id(&self) -> usize {
        Arc::as_ptr(&self.0) as *const u8 as usize
    }
    fn param_id_at(&self, at: usize) -> Option<u32> {
        (at == 0 && matches!(*self.0.lock().unwrap(), Kind::Gain(_))).then_some(1)
    }
    fn has_param(&self, id: u32) -> bool {
        id == 1 && matches!(*self.0.lock().unwrap(), Kind::Gain(_))
    }
}

/// One instance for each effect id, made when first asked for.
#[derive(Default)]
struct Rig(Mutex<Vec<(i64, Arc<Mutex<Kind>>)>>);

impl PluginProvider for Rig {
    fn create(&self, req: &HostedRequest) -> Result<Box<dyn HostedFx>, String> {
        let mut made = self.0.lock().unwrap();
        let id = req.effect.id;
        if !made.iter().any(|(i, _)| *i == id) {
            made.push((id, Arc::new(Mutex::new(Kind::new(id, req.sample_rate)))));
        }
        let (_, kind) = made.iter().find(|(i, _)| *i == id).unwrap();
        Ok(Box::new(Fake(Arc::clone(kind))))
    }
}

/// An effect chain: (effect id, bypassed).
type Chain = &'static [(i64, bool)];

fn project(chain: Chain) -> Project {
    let mut p = base_project();
    add_audio_track(&mut p, 1, "a", 600.0);
    let fx = &mut p.tracks.last_mut().unwrap().effects;
    for (id, bypassed) in chain {
        let mut e = Effect::new(*id, EffectKind::Plugin, Vec::new());
        e.bypassed = *bypassed;
        fx.push(e);
    }
    p
}

/// What the live engine plays of `x` through `chains[0]`, going on to each next chain at the frame given with it.
fn played(rate: u32, x: &[f32], chains: &[(usize, Chain)]) -> Vec<f32> {
    let mut srcs = MemorySources::new();
    let mut a = stereo(x.to_vec(), x.to_vec());
    a.sample_rate = rate;
    srcs.insert("a", a);
    let settings = RenderSettings {
        sample_rate: rate,
        tail_seconds: 60.0,
        ..Default::default()
    };
    let rig = Rig::default();
    let make = |c| Renderer::new_shared_with(&project(c), &srcs, &settings, Some(&rig));
    let (mut eng, ctl) = LiveEngine::new(Some(make(chains[0].1)), rate);
    ctl.transport.send(Command::Play);
    let mut out = Vec::new();
    let mut buf = [0.0f32; BLOCK * 2];
    let mut next = 1;
    while out.len() + BLOCK <= x.len() {
        if chains.get(next).is_some_and(|(at, _)| out.len() >= *at) {
            ctl.swap.submit(make(chains[next].1));
            next += 1;
        }
        eng.process(&mut buf, 2);
        out.extend(buf.iter().step_by(2));
    }
    out
}

fn rms(a: &[f32]) -> f64 {
    (a.iter().map(|v| f64::from(*v).powi(2)).sum::<f64>() / a.len().max(1) as f64).sqrt()
}

fn step(a: &[f32]) -> f64 {
    a.windows(2)
        .fold(0.0, |m, w| m.max(f64::from((w[1] - w[0]).abs())))
}

fn db(x: f64) -> f64 {
    20.0 * x.max(1e-9).log10()
}

/// Two plug-ins change places, at six moments each: the largest step around it (against the larger of the two orders),
/// the quietest and loudest 2.5 ms of the 30 ms from the edit on (against the two orders), and the energy of the
/// difference to the new order 10 to 30 ms after.
fn reorder(rate: u32, x: &[f32], a: Chain, b: Chain) -> (f64, f64, f64, f64) {
    let old = played(rate, x, &[(0, a)]);
    let new = played(rate, x, &[(0, b)]);
    let ms = rate as usize / 1000;
    let floor = rms(&old).max(rms(&new)) * 0.1;
    let (mut worst, mut low, mut high, mut after) = (0.0f64, 0.0f64, 0.0f64, -200.0f64);
    let own = step(&old).max(step(&new));
    for k in 0..6 {
        let change = rate as usize / 5 + k * 71 * ms;
        let got = played(rate, x, &[(0, a), (change, b)]);
        worst = worst.max(step(&got[change - 2..change + 30 * ms]) / own);
        for w in 0..12 {
            let r = change + w * 5 * ms / 2..change + (w + 1) * 5 * ms / 2;
            let (p, q) = (rms(&old[r.clone()]), rms(&new[r.clone()]));
            let is = rms(&got[r]);
            if p.min(q) > floor {
                low = low.min(db(is / p.min(q)));
                high = high.max(db(is / p.max(q)));
            }
        }
        let r = change + 10 * ms..change + 30 * ms;
        let diff: Vec<f32> = got[r.clone()]
            .iter()
            .zip(&new[r.clone()])
            .map(|(a, b)| a - b)
            .collect();
        if rms(&new[r.clone()]) > floor {
            after = after.max(db(rms(&diff) / rms(&new[r])));
        }
    }
    (worst, low, high, after)
}

/// The same change of order made by hand on one instance of each, from one sample to the next, with nothing in between:
/// what the plug-ins' own memory does, which no host that keeps the one instance can take away.
fn bare(rate: u32, x: &[f32], a: Chain, b: Chain, change: usize) -> Vec<f32> {
    let mut made: Vec<(i64, Kind)> = a.iter().map(|&(id, _)| (id, Kind::new(id, rate))).collect();
    let at = change.div_ceil(BLOCK) * BLOCK;
    (0..x.len())
        .map(|k| {
            let chain = if k < at { a } else { b };
            chain.iter().fold(x[k], |v, (id, _)| {
                let (_, kind) = made.iter_mut().find(|(i, _)| i == id).unwrap();
                kind.sample(0, v)
            })
        })
        .collect()
}

#[test]
fn a_reorder_adds_nothing_to_what_the_plugins_own_memory_does() {
    println!("rate | pair | material | level low / high dB: engine, by hand | step after the switch: engine, by hand");
    let pairs: [(&str, Chain, Chain); 3] = [
        (
            "drive/filter",
            &[(DRIVE, false), (FILTER, false)],
            &[(FILTER, false), (DRIVE, false)],
        ),
        (
            "echo/drive",
            &[(ECHO, false), (DRIVE, false)],
            &[(DRIVE, false), (ECHO, false)],
        ),
        (
            "gain/drive (no memory)",
            &[(GAIN, false), (DRIVE, false)],
            &[(DRIVE, false), (GAIN, false)],
        ),
    ];
    for rate in RATES {
        for (pair, a, b) in pairs {
            for (name, x) in material(f64::from(rate)) {
                let old = played(rate, &x, &[(0, a)]);
                let new = played(rate, &x, &[(0, b)]);
                let ms = rate as usize / 1000;
                let floor = rms(&old).max(rms(&new)) * 0.1;
                let own = step(&old).max(step(&new));
                for k in 0..6 {
                    let change = rate as usize / 5 + k * 71 * ms;
                    let got = played(rate, &x, &[(0, a), (change, b)]);
                    let hand = bare(rate, &x, a, b, change);
                    let at = change.div_ceil(BLOCK) * BLOCK;
                    let level = |v: &[f32]| {
                        let (mut low, mut high) = (0.0f64, 0.0f64);
                        for w in 0..12 {
                            let r = change + w * 5 * ms / 2..change + (w + 1) * 5 * ms / 2;
                            let (p, q) = (rms(&old[r.clone()]), rms(&new[r.clone()]));
                            let is = rms(&v[r]);
                            if p.min(q) > floor {
                                low = low.min(db(is / p.min(q)));
                                high = high.max(db(is / p.max(q)));
                            }
                        }
                        (low, high)
                    };
                    let (e, h) = (level(&got), level(&hand));
                    // (by hand, the jump at the switch itself is left out: that one the engine does take away)
                    let after = step(&hand[at..at + 20 * ms]) / own;
                    let heard = step(&got[at - 1..at + 20 * ms]) / own;
                    if k == 0 {
                        println!(
                            "{rate} | {pair} | {name} | {:.1}/{:.1}, {:.1}/{:.1} | {heard:.2}, {after:.2}",
                            e.0, e.1, h.0, h.1
                        );
                    }
                    let case = format!("{rate} {pair} {name} change {k}");
                    assert!(
                        e.0 > h.0 - 2.0 && e.1 < h.1 + 2.0,
                        "{case}: level {e:?} by hand {h:?}"
                    );
                    // (the ramp that takes the jump away has a slope of its own, which on a low tone adds to the
                    // tone's)
                    assert!(
                        heard <= after.max(1.0) + 0.3,
                        "{case}: step {heard} by hand {after}"
                    );
                }
            }
        }
    }
}

#[test]
fn two_plugins_changing_places_measured() {
    println!("rate | pair | material | largest step (x) | level low / high dB | difference to the new order 10-30 ms after, dB");
    let pairs: [(&str, Chain, Chain); 2] = [
        (
            "drive/filter",
            &[(DRIVE, false), (FILTER, false)],
            &[(FILTER, false), (DRIVE, false)],
        ),
        (
            "echo/drive",
            &[(ECHO, false), (DRIVE, false)],
            &[(DRIVE, false), (ECHO, false)],
        ),
    ];
    for rate in RATES {
        for (pair, a, b) in pairs {
            for (name, x) in material(f64::from(rate)) {
                let (s, low, high, after) = reorder(rate, &x, a, b);
                println!("{rate} | {pair} | {name} | {s:.2} | {low:.1} / {high:.1} | {after:.1}");
                // measured: at most 2.1 x, -5.2 dB and +4.2 dB; what is left of each is the plug-ins' memory (see
                // `a_reorder_adds_nothing_to_what_the_plugins_own_memory_does`). Without memory in the way, the
                // smoothing alone moves the level by at most 1.7 dB.
                let (lowest, highest) = if pair == "drive/filter" {
                    (-2.0, 1.5)
                } else {
                    (-5.5, 4.5)
                };
                assert!(
                    s < 2.2 && low > lowest && high < highest,
                    "{rate} {pair} {name}: {s} {low} {high}"
                );
            }
        }
    }
}

/// What the echo alone would still put out after it stops hearing `x` at frame `change` (the fake, run by hand).
fn echo_tail(rate: u32, x: &[f32], change: usize) -> Vec<f32> {
    let mut echo = Kind::new(ECHO, rate);
    (0..x.len())
        .map(|k| {
            let input = if k < change { x[k] } else { 0.0 };
            echo.sample(0, input) - input
        })
        .collect()
}

/// An echo that is removed, bypassed or replaced (by one of another time) while it rings: what of its tail is heard in the
/// 400 ms from 20 ms after the edit on, against what the echo would still put out, and how far the whole differs from
/// "the signal plus that tail" (with the new echo, which hears both, behind it).
#[test]
fn the_tail_of_a_plugin_that_goes_measured() {
    println!("rate | edit | material | tail heard dB | difference to signal + tail dB | largest step (x)");
    let edits: [(&str, Chain); 3] = [
        ("removed", &[]),
        ("bypassed", &[(ECHO, true)]),
        ("replaced", &[(OTHER_ECHO, false)]),
    ];
    for rate in RATES {
        for (edit, to) in edits {
            for (name, x) in material(f64::from(rate)) {
                let ms = rate as usize / 1000;
                let change = rate as usize * 3 / 10;
                let got = played(rate, &x, &[(0, &[(ECHO, false)]), (change, to)]);
                let tail = echo_tail(rate, &x, change);
                let r = change + 20 * ms..change + 420 * ms;
                let mut ideal: Vec<f32> = x.iter().zip(&tail).map(|(a, b)| a + b).collect();
                // what of it is not the old tail
                let mut rest = x.clone();
                if edit == "replaced" {
                    let mut other = Kind::new(OTHER_ECHO, rate);
                    for k in change..x.len() {
                        let y = ideal[k];
                        ideal[k] = other.sample(0, y);
                        rest[k] = ideal[k] - tail[k];
                    }
                }
                let heard: Vec<f32> = got[r.clone()]
                    .iter()
                    .zip(&rest[r.clone()])
                    .map(|(a, b)| a - b)
                    .collect();
                let diff: Vec<f32> = got[r.clone()]
                    .iter()
                    .zip(&ideal[r.clone()])
                    .map(|(a, b)| a - b)
                    .collect();
                let level = db(rms(&heard) / rms(&tail[r.clone()]));
                let diff = db(rms(&diff) / rms(&ideal[r.clone()]));
                let around = change - 2..change + 30 * ms;
                let jump = step(&got[around.clone()]) / step(&ideal).max(step(&x));
                println!("{rate} | {edit} | {name} | {level:.1} | {diff:.1} | {jump:.2}");
                // measured: the tail within 0.2 dB, a difference of at most -23.7 dB, no step above 0.95 x
                assert!(
                    level.abs() < 1.0 && diff < -20.0 && jump < 1.2,
                    "{rate} {edit} {name}: {level} {diff} {jump}"
                );
            }
        }
    }
}

/// What an edit of an echo that rings is meant to sound like, made by hand from the same fakes. The one that goes hears
/// its input fade out over 10 ms while the signal past it fades in, and rings on; one that arrives hears all of that from
/// the start and is faded in by its output over the same 10 ms.
fn intended(rate: u32, x: &[f32], change: usize, replaced: bool) -> Vec<f32> {
    let at = change.div_ceil(BLOCK) * BLOCK;
    let step = (1.0 / (0.010 * f64::from(rate))) as f32;
    let shaped = |level: f32| 0.5 - 0.5 * (std::f32::consts::PI * level).cos();
    let mut old = Kind::new(ECHO, rate);
    let mut new = Kind::new(OTHER_ECHO, rate);
    x.iter()
        .enumerate()
        .map(|(k, &x)| {
            if k < at {
                return old.sample(0, x);
            }
            let gone = ((k - at) as f32 * step).min(1.0);
            let (keeps, comes) = (shaped(1.0 - gone), shaped(gone));
            let y = x * (1.0 - keeps) + old.sample(0, x * keeps);
            if replaced {
                y * (1.0 - comes) + new.sample(0, y) * comes
            } else {
                y
            }
        })
        .collect()
}

/// The whole of what is heard after an echo is removed, bypassed or replaced is what `intended` says, to the sample
/// (rounding aside): no tail is lost, no audio doubled or missing, no step added. What differs between the two echoes
/// themselves is in the reference and is no artifact.
#[test]
fn removing_and_replacing_make_the_intended_sound_and_nothing_else() {
    println!("rate | edit | largest difference from the intended sound, all materials");
    let edits: [(&str, Chain); 3] = [
        ("removed", &[]),
        ("bypassed", &[(ECHO, true)]),
        ("replaced", &[(OTHER_ECHO, false)]),
    ];
    for rate in RATES {
        for (edit, to) in edits {
            let mut worst = 0.0f32;
            for (name, x) in material(f64::from(rate)) {
                for k in 0..4 {
                    let change = rate as usize / 5 + k * 71 * (rate as usize / 1000);
                    let got = played(rate, &x, &[(0, &[(ECHO, false)]), (change, to)]);
                    let want = intended(rate, &x, change, edit == "replaced");
                    // (from where the start of playback has faded in)
                    let from = rate as usize / 20;
                    let off = got[from..]
                        .iter()
                        .zip(&want[from..])
                        .fold(0.0f32, |m, (a, b)| m.max((a - b).abs()));
                    assert!(off < 1e-4, "{rate} {edit} {name} {k}: {off}");
                    worst = worst.max(off);
                }
            }
            println!("{rate} | {edit} | {worst:.7}");
        }
    }
}

/// Two plug-ins behind pipelines change places. For as long as audio made in the old order is still on its way (the two
/// pipelines) the output is a mixture: what one of them had already processed goes through it again, which for a gain of
/// -12 dB is a dip of that much or more. One instance of each cannot avoid it. From then on it is the new order to the
/// sample, and nothing old comes later.
#[test]
fn a_reorder_of_plugins_in_workers_is_over_when_their_pipelines_are() {
    const A: Chain = &[(PIPED_GAIN, false), (PIPED_DRIVE, false)];
    const B: Chain = &[(PIPED_DRIVE, false), (PIPED_GAIN, false)];
    for rate in RATES {
        for (name, x) in material(f64::from(rate)) {
            let new = played(rate, &x, &[(0, B)]);
            for k in 0..4 {
                let change = rate as usize / 5 + k * 71 * (rate as usize / 1000);
                let got = played(rate, &x, &[(0, A), (change, B)]);
                let at = change.div_ceil(BLOCK) * BLOCK;
                let over = at + 2 * PIPE + rate as usize * 3 / 1000;
                let off = got[over..]
                    .iter()
                    .zip(&new[over..])
                    .fold(0.0f32, |m, (a, b)| m.max((a - b).abs()));
                assert!(off < 1e-5, "{rate} {name} {k}: {off}");
                // and in between, it is what one instance of each behind its pipeline gives when they are swapped
                // by hand (apart from the ramp that takes the jump at the switch away): nothing lost or doubled
                // that the pipelines did not already hold
                // (the engine reads the track's audio ahead by the latency of its chain)
                let ahead: Vec<f32> = x[2 * PIPE..].to_vec();
                let hand = bare(rate, &ahead, A, B, change);
                let from = at + rate as usize * 3 / 1000;
                let off = got[from..]
                    .iter()
                    .zip(&hand[from..])
                    .fold(0.0f32, |m, (a, b)| m.max((a - b).abs()));
                assert!(off < 1e-5, "{rate} {name} {k}: not the plain swap: {off}");
            }
        }
    }
}

/// `project(chain)` with one more track that has nothing on it: beside the change of the chain, the strips are not the
/// same ones any more, so the edit is not one of the plug-ins alone.
fn with_another_track(chain: Chain) -> Project {
    let mut p = project(chain);
    add_audio_track(&mut p, 2, "a", 600.0);
    p.clips.retain(|c| c.track_id != 2);
    p
}

/// What the live engine plays of `x` through `a`, going on to the project `b` at frame `change`, and the number of frames
/// after which it said the change-over was over.
fn edited(rate: u32, x: &[f32], a: Chain, b: &Project, change: usize) -> (Vec<f32>, usize) {
    edited_from(rate, x, &project(a), b, change)
}

fn edited_from(rate: u32, x: &[f32], a: &Project, b: &Project, change: usize) -> (Vec<f32>, usize) {
    let mut srcs = MemorySources::new();
    let mut s = stereo(x.to_vec(), x.to_vec());
    s.sample_rate = rate;
    srcs.insert("a", s);
    let settings = RenderSettings {
        sample_rate: rate,
        tail_seconds: 60.0,
        ..Default::default()
    };
    let rig = Rig::default();
    let make = |p: &Project| Renderer::new_shared_with(p, &srcs, &settings, Some(&rig));
    let (mut eng, ctl) = LiveEngine::new(Some(make(a)), rate);
    ctl.transport.send(Command::Play);
    let mut out = Vec::new();
    let mut buf = [0.0f32; BLOCK * 2];
    let (mut handed, mut over) = (None, 0);
    while out.len() + BLOCK <= x.len() {
        if handed.is_none() && out.len() >= change {
            handed = Some((ctl.swap.submit(make(b)), out.len()));
        }
        eng.process(&mut buf, 2);
        out.extend(buf.iter().step_by(2));
        if let Some((number, at)) = handed {
            if over == 0 && ctl.transport.settled_generation() >= number {
                over = out.len() - at;
            }
        }
    }
    (out, over)
}

/// Plug-ins change places (and one that rings is removed) in the same edit as something else: they go on in their new
/// places exactly as when that is all that happens. No sound is worked out from what was heard before.
#[test]
fn a_reorder_beside_other_changes_is_the_same_as_alone() {
    const CASES: [(Chain, Chain); 3] = [
        (
            &[(DRIVE, false), (FILTER, false)],
            &[(FILTER, false), (DRIVE, false)],
        ),
        (
            &[(ECHO, false), (DRIVE, false), (FILTER, false)],
            &[(FILTER, false), (DRIVE, false)],
        ),
        (
            &[(PIPED_GAIN, false), (PIPED_DRIVE, false)],
            &[(PIPED_DRIVE, false), (PIPED_GAIN, false)],
        ),
    ];
    for rate in RATES {
        for (a, b) in CASES {
            for (name, x) in material(f64::from(rate)) {
                let change = rate as usize / 4;
                let (alone, _) = edited(rate, &x, a, &project(b), change);
                let (beside, _) = edited(rate, &x, a, &with_another_track(b), change);
                let off = alone
                    .iter()
                    .zip(&beside)
                    .fold(0.0f32, |m, (p, q)| m.max((p - q).abs()));
                assert!(off < 1e-6, "{rate} {name}: {off}");
            }
        }
    }
}

/// The engine says a change-over is over only when nothing made before it is still on its way: at once (within its own
/// fade) without pipelines, and not before the pipelines of both plug-ins with them.
#[test]
fn the_engine_says_when_a_change_over_is_over() {
    for rate in RATES {
        let x = &material(f64::from(rate))[3].1;
        let fade = rate as usize / 100 + BLOCK;
        let (_, plain) = edited(
            rate,
            x,
            &[(DRIVE, false), (FILTER, false)],
            &project(&[(FILTER, false), (DRIVE, false)]),
            rate as usize / 4,
        );
        assert!(plain > 0 && plain <= fade, "{rate}: {plain}");
        let (_, piped) = edited(
            rate,
            x,
            &[(PIPED_GAIN, false), (PIPED_DRIVE, false)],
            &project(&[(PIPED_DRIVE, false), (PIPED_GAIN, false)]),
            rate as usize / 4,
        );
        assert!(
            piped >= 2 * PIPE && piped <= 2 * PIPE + fade,
            "{rate}: {piped}"
        );
    }
}

/// The plug-ins run by hand, one instance each, with the chain changing at the block boundaries given.
fn by_hand(rate: u32, x: &[f32], chains: &[(usize, Chain)]) -> Vec<f32> {
    let mut made: Vec<(i64, Kind)> = chains[0]
        .1
        .iter()
        .map(|&(id, _)| (id, Kind::new(id, rate)))
        .collect();
    let mut now = 0;
    (0..x.len())
        .map(|k| {
            while chains
                .get(now + 1)
                .is_some_and(|c| k >= c.0.div_ceil(BLOCK) * BLOCK)
            {
                now += 1;
            }
            chains[now].1.iter().fold(x[k], |v, (id, _)| {
                let (_, kind) = made.iter_mut().find(|(i, _)| i == id).unwrap();
                kind.sample(0, v)
            })
        })
        .collect()
}

fn largest_difference(a: &[f32], b: &[f32]) -> f32 {
    a.iter().zip(b).fold(0.0, |m, (p, q)| m.max((p - q).abs()))
}

/// Dynamics, reverbs and feedback delays changing places. The claim is asserted to the sample: from 3 ms after the change
/// what is heard is what the same instances give when swapped by hand, so no tail is cut, nothing is predicted and nothing
/// is added. How far that is from "the new order had always been" is the plug-ins' own memory; it is measured and printed.
#[test]
fn effects_with_memory_change_places_as_their_instances_do() {
    const PAIRS: [(&str, Chain, Chain); 4] = [
        (
            "reverb/compressor",
            &[(REVERB, false), (COMP, false)],
            &[(COMP, false), (REVERB, false)],
        ),
        (
            "delay/delay",
            &[(ECHO, false), (OTHER_ECHO, false), (DRIVE, false)],
            &[(DRIVE, false), (OTHER_ECHO, false), (ECHO, false)],
        ),
        (
            "reverb/reverb",
            &[(REVERB, false), (DRIVE, false), (OTHER_REVERB, false)],
            &[(OTHER_REVERB, false), (DRIVE, false), (REVERB, false)],
        ),
        (
            "compressor/drive",
            &[(COMP, false), (DRIVE, false)],
            &[(DRIVE, false), (COMP, false)],
        ),
    ];
    println!("rate | pair | material | against 'new order always', 3-30 ms after: peak dB (new = 0), RMS difference dB | within -40 dB after ms | largest step (x)");
    for rate in RATES {
        let ms = rate as usize / 1000;
        for (pair, a, b) in PAIRS {
            for (name, x) in material(f64::from(rate)) {
                let change = rate as usize / 5;
                let new = played(rate, &x, &[(0, b)]);
                let old = played(rate, &x, &[(0, a)]);
                let got = played(rate, &x, &[(0, a), (change, b)]);
                let hand = by_hand(rate, &x, &[(0, a), (change, b)]);
                let from = change.div_ceil(BLOCK) * BLOCK + 3 * ms;
                let off = largest_difference(&got[from..], &hand[from..]);
                assert!(off < 1e-5, "{rate} {pair} {name}: {off}");
                let r = from..change + 30 * ms;
                let peak = |v: &[f32]| v[r.clone()].iter().fold(0.0f32, |m, s| m.max(s.abs()));
                let diff: Vec<f32> = r.clone().map(|k| got[k] - new[k]).collect();
                let window = 10 * ms;
                let mut within = None;
                let mut k = from;
                while k + window <= got.len() {
                    let d: Vec<f32> = (k..k + window).map(|i| got[i] - new[i]).collect();
                    let near = rms(&d) <= rms(&new[k..k + window]) * 0.01 + 1e-5;
                    within = match (near, within) {
                        (true, None) => Some(k - change),
                        (true, w) => w,
                        (false, _) => None,
                    };
                    k += window;
                }
                let jump = step(&got[change - 2..change + 30 * ms]) / step(&old).max(step(&new));
                println!(
                    "{rate} | {pair} | {name} | {:.1}, {:.1} | {} | {jump:.2}",
                    db(f64::from(peak(&got)) / f64::from(peak(&new))),
                    db(rms(&diff) / rms(&new[r.clone()])),
                    within.map_or("not in 1 s".into(), |w| format!(
                        "{:.0}",
                        w as f64 / ms as f64
                    )),
                );
            }
        }
    }
}

/// The order changes at every block, forty times over: each instance still hears each sample once, in the order of the
/// moment, and what is left at the end is exactly the instances swapped by hand.
#[test]
fn a_reorder_repeated_every_block_stays_the_plain_swap() {
    const A: Chain = &[(ECHO, false), (DRIVE, false), (FILTER, false)];
    const B: Chain = &[(FILTER, false), (ECHO, false), (DRIVE, false)];
    for rate in RATES {
        for (name, x) in material(f64::from(rate)) {
            let start = rate as usize / 5 / BLOCK * BLOCK;
            let mut chains: Vec<(usize, Chain)> = vec![(0, A)];
            for k in 0..41 {
                chains.push((start + k * BLOCK, if k % 2 == 0 { B } else { A }));
            }
            let got = played(rate, &x, &chains);
            assert!(got.iter().all(|s| s.is_finite() && s.abs() <= 1.0));
            let hand = by_hand(rate, &x, &chains);
            let from = start + 41 * BLOCK + rate as usize * 6 / 1000;
            let off = largest_difference(&got[from..], &hand[from..]);
            assert!(off < 1e-5, "{rate} {name}: {off}");
        }
    }
}

/// A reorder while a parameter of one of the two is automated: the values go on reaching that instance in its new place,
/// and (these two keep no memory) from 3 ms after the change it is the new order with its automation, to the sample.
#[test]
fn automation_follows_a_plugin_to_its_new_place() {
    use yamaar_model::fx::{AutoPoint, AutoTarget, Curve};
    use yamaar_model::routing::ChannelRef;
    const A: Chain = &[(GAIN, false), (DRIVE, false)];
    const B: Chain = &[(DRIVE, false), (GAIN, false)];
    let automated = |chain| {
        let mut p = project(chain);
        p.settings.automation_read = true;
        let target = AutoTarget::Effect {
            channel: ChannelRef::TrackStrip(1),
            effect: GAIN,
            param: 1,
        };
        let point = |beat: f64, value: f64| AutoPoint {
            beat,
            value,
            curve: Some(Curve::Linear),
        };
        let curve = vec![point(0.0, 0.1), point(4.0, 0.9)];
        yamaar_model::autoclip::add(&mut p, target, "Gain", (0.0, 8.0), Some(curve), (0, 0))
            .unwrap();
        p
    };
    for rate in RATES {
        for (name, x) in material(f64::from(rate)) {
            let change = rate as usize / 3;
            let (got, _) = edited_from(rate, &x, &automated(A), &automated(B), change);
            let (new, _) = edited_from(rate, &x, &automated(B), &automated(B), change);
            let (fixed, _) = edited_from(rate, &x, &project(B), &project(B), change);
            let from = change.div_ceil(BLOCK) * BLOCK + rate as usize * 3 / 1000;
            assert!(
                largest_difference(&new[from..], &fixed[from..]) > 1e-3,
                "{rate} {name}: the automation is not heard"
            );
            let off = largest_difference(&got[from..], &new[from..]);
            assert!(off < 1e-5, "{rate} {name}: {off}");
        }
    }
}

/// What the live engine plays when the plug-ins of `b` are second instances, as the host makes them for a new order (see
/// `PluginRegistry::renew`): the changes are handed in at the frames given.
fn renewed(rate: u32, x: &[f32], a: Chain, changes: &[(usize, Chain)]) -> Vec<f32> {
    let mut srcs = MemorySources::new();
    let mut audio = stereo(x.to_vec(), x.to_vec());
    audio.sample_rate = rate;
    srcs.insert("a", audio);
    let settings = RenderSettings {
        sample_rate: rate,
        tail_seconds: 60.0,
        ..Default::default()
    };
    let rig = Rig::default();
    let make = |c| Renderer::new_shared_with(&project(c), &srcs, &settings, Some(&rig));
    let (mut eng, ctl) = LiveEngine::new(Some(make(a)), rate);
    ctl.transport.send(Command::Play);
    let mut out = Vec::new();
    let mut buf = [0.0f32; BLOCK * 2];
    let mut next = 0;
    while out.len() + BLOCK <= x.len() {
        if let Some(&(at, chain)) = changes.get(next) {
            if out.len() >= at {
                // (the instances so far stay with the renderers that have them)
                rig.0.lock().unwrap().clear();
                ctl.swap.submit(make(chain));
                next += 1;
            }
        }
        eng.process(&mut buf, 2);
        out.extend(buf.iter().step_by(2));
    }
    out
}

/// Eight seconds of each kind of material: the second over and over.
fn long_material(rate: u32) -> Vec<(&'static str, Vec<f32>)> {
    material(f64::from(rate))
        .into_iter()
        .map(|(name, x)| (name, x.repeat(8)))
        .collect()
}

const PAIRS: [(&str, Chain, Chain); 6] = [
    (
        "saturator/filter",
        &[(DRIVE, false), (FILTER, false)],
        &[(FILTER, false), (DRIVE, false)],
    ),
    (
        "echo/saturator",
        &[(ECHO, false), (DRIVE, false)],
        &[(DRIVE, false), (ECHO, false)],
    ),
    (
        "reverb/compressor",
        &[(REVERB, false), (COMP, false)],
        &[(COMP, false), (REVERB, false)],
    ),
    (
        "compressor/saturator",
        &[(COMP, false), (DRIVE, false)],
        &[(DRIVE, false), (COMP, false)],
    ),
    (
        "two echoes",
        &[(ECHO, false), (OTHER_ECHO, false)],
        &[(OTHER_ECHO, false), (ECHO, false)],
    ),
    (
        "two reverbs",
        &[(REVERB, false), (OTHER_REVERB, false)],
        &[(OTHER_REVERB, false), (REVERB, false)],
    ),
];

#[test]
fn second_instances_make_the_new_order_what_it_had_always_been() {
    println!("rate | pair | material | before: max diff | level during the change dB low/high | step | after: max diff");
    for rate in [44100u32, 96000] {
        let ms = rate as usize / 1000;
        for (material, x) in long_material(rate) {
            for (pair, a, b) in PAIRS {
                let change = rate as usize;
                let got = renewed(rate, &x, a, &[(change, b)]);
                let old = played(rate, &x, &[(0, a)]);
                let new = played(rate, &x, &[(0, b)]);
                // the change is heard after four seconds of warm-up and a 20 ms crossfade
                let heard = change + 4 * rate as usize;
                let over = heard + 40 * ms + BLOCK;
                let before = largest_difference(&got[..heard - BLOCK], &old[..heard - BLOCK]);
                let after = largest_difference(&got[over..], &new[over..]);
                let own = step(&old).max(step(&new)).max(1e-9);
                let jump = step(&got[heard - 30 * ms..over]) / own;
                let floor = rms(&old).max(rms(&new)) * 0.1;
                let (mut low, mut high) = (0.0f64, 0.0f64);
                for w in 0..24 {
                    let from = heard - 10 * ms + w * 5 * ms / 2;
                    let r = from..from + 5 * ms / 2;
                    let (p, q) = (rms(&old[r.clone()]), rms(&new[r.clone()]));
                    if p.min(q) > floor {
                        low = low.min(db(rms(&got[r.clone()]) / p.min(q)));
                        high = high.max(db(rms(&got[r]) / p.max(q)));
                    }
                }
                println!("{rate} | {pair} | {material} | {before:.7} | {low:.2} / {high:.2} | {jump:.2} | {after:.7}");
                let case = format!("{pair}, {material}, {rate}");
                assert!(before < 1e-6, "{case}: the old order until then: {before}");
                assert!(after < 2e-3, "{case}: the new order as if always: {after}");
            }
        }
    }
}

#[test]
fn another_change_or_a_return_during_the_warm_up_is_heard_as_it_should_be() {
    let rate = 48000u32;
    let s = rate as usize;
    let (_, a, b) = PAIRS[1];
    for (material, x) in long_material(rate) {
        let x: Vec<f32> = x.repeat(2);
        // back before the new order was heard: what is heard stays the old order throughout
        let got = renewed(rate, &x, a, &[(s, b), (2 * s, a)]);
        let old = played(rate, &x, &[(0, a)]);
        let d = largest_difference(&got, &old);
        assert!(d < 2e-3, "{material}: undone during the warm-up: {d}");
        // a new order every second for five seconds: the old one until the last has warmed
        let many: Vec<(usize, Chain)> = (1..=5)
            .map(|k| (k * s, if k % 2 == 1 { b } else { a }))
            .collect();
        let got = renewed(rate, &x, a, &many);
        let new = played(rate, &x, &[(0, b)]);
        let early = largest_difference(&got[..9 * s - BLOCK], &old[..9 * s - BLOCK]);
        let late = largest_difference(&got[10 * s..], &new[10 * s..]);
        println!("{material}: repeated: before {early:.7}, after {late:.7}");
        assert!(early < 2e-3 && late < 2e-3, "{material}: {early} {late}");
    }
}

#[test]
fn a_plugin_taken_out_while_a_new_order_warms_rings_out_after_it() {
    let rate = 48000u32;
    let s = rate as usize;
    let a: Chain = &[(REVERB, false), (DRIVE, false), (ECHO, false)];
    let reordered: Chain = &[(DRIVE, false), (REVERB, false), (ECHO, false)];
    let without: Chain = &[(DRIVE, false), (REVERB, false)];
    for (material, x) in long_material(rate) {
        let x: Vec<f32> = x.repeat(2);
        let got = renewed(rate, &x, a, &[(s, reordered), (2 * s, without)]);
        let old = played(rate, &x, &[(0, a)]);
        let new = played(rate, &x, &[(0, without)]);
        let early = largest_difference(&got[..5 * s - BLOCK], &old[..5 * s - BLOCK]);
        // the echo that was taken out is heard no more once its repeats have died away
        let late = largest_difference(&got[10 * s..], &new[10 * s..]);
        assert!(
            early < 2e-3,
            "{material}: the old sound until warmed: {early}"
        );
        assert!(late < 2e-3, "{material}: and then the new one: {late}");
        let own = step(&old).max(step(&new)).max(1e-9);
        let jump = step(&got[4 * s..7 * s]) / own;
        assert!(jump < 1.5, "{material}: no jump at the change: {jump}");
    }
}

#[test]
fn stop_and_seek_during_a_warm_up_end_it_without_a_leftover() {
    let rate = 48000u32;
    let (_, a, b) = PAIRS[2];
    let mut srcs = MemorySources::new();
    let x = long_material(rate).remove(3).1;
    let mut audio = stereo(x.clone(), x.clone());
    audio.sample_rate = rate;
    srcs.insert("a", audio);
    let settings = RenderSettings {
        sample_rate: rate,
        tail_seconds: 60.0,
        ..Default::default()
    };
    for command in [Command::Stop, Command::Pause, Command::Seek(0)] {
        let rig = Rig::default();
        let make = |c| Renderer::new_shared_with(&project(c), &srcs, &settings, Some(&rig));
        let (mut eng, ctl) = LiveEngine::new(Some(make(a)), rate);
        ctl.transport.send(Command::Play);
        let mut buf = [0.0f32; BLOCK * 2];
        for _ in 0..200 {
            eng.process(&mut buf, 2);
        }
        rig.0.lock().unwrap().clear();
        let number = ctl.swap.submit(make(b));
        for _ in 0..200 {
            eng.process(&mut buf, 2);
        }
        assert!(ctl.transport.preparing_frames() > 0, "{command:?}: warming");
        assert!(ctl.transport.settled_generation() < number);
        ctl.transport.send(command);
        for _ in 0..200 {
            eng.process(&mut buf, 2);
        }
        assert_eq!(ctl.transport.preparing_frames(), 0, "{command:?}");
        assert!(ctl.transport.settled_generation() >= number, "{command:?}");
    }
}
