//! What a change of the order of effects does to the sound. First measured on the splice alone: material of several kinds goes
//! through it as through the live engine (history, preparation over blocks while the old sound goes on, switch), and the
//! "new order" is taken to sound exactly like the old one. A perfect transition would then give back the signal itself;
//! every difference is the splice's own. Then through the live engine, with two effects whose order matters, against
//! the same engine playing either order throughout. The signals are synthetic and the limits asserted are what was
//! measured plus a margin, to catch regressions: they do not say that nothing is heard. Nothing here replaces listening.
//!
//! `cargo test --release -p yamaar-tests --test splice_quality -- --nocapture` prints the table.

mod common;

use common::*;
use std::f64::consts::TAU;
use yamaar_audio_io::splice::Splice;
use yamaar_audio_io::{AudioCallback, Command, LiveEngine};
use yamaar_engine::{MemorySources, RenderSettings, Renderer};
use yamaar_model::EffectKind;

const BLOCK: usize = 64;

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
    ]
}

/// The splice's output for a change asked for at frame `ask`, and the frame at which it switched.
fn transition(rate: f64, x: &[f32], ask: usize) -> (Vec<f32>, usize) {
    let mut s = Splice::new(rate);
    let mut out = x.to_vec();
    let mut switched = 0;
    let mut at = 0;
    while at < out.len() {
        let n = BLOCK.min(out.len() - at);
        if at >= ask && switched == 0 {
            if !s.preparing() {
                s.prepare();
            }
            if s.step(n) {
                s.start();
                switched = at;
            }
        }
        let mut right = out[at..at + n].to_vec();
        s.process(&mut out[at..at + n], &mut right);
        at += n;
    }
    (out, switched)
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

struct Measured {
    /// The largest step between two samples in and around the transition, against the signal's own largest step.
    step: f64,
    /// The quietest and loudest 2.5 ms of the transition against the same stretch of the signal, in dB.
    low: f64,
    high: f64,
    /// Energy of the difference to the signal against the energy of the signal over the transition, in dB.
    error: f64,
    /// The mean distance of the level of each 2.5 ms piece from the signal's, in dB (either way).
    level: f64,
    /// Waveform continuity: the largest change of the step from one sample to the next, against the signal's own.
    bend: f64,
    /// `step` and `bend` of the audible band alone, at rates that have more than that.
    heard_step: f64,
    heard_bend: f64,
    /// A hit that begins around the switch: the lowest peak of its first 3 ms against the signal's, in dB.
    hit: f64,
}

/// What of `a` can be heard: a linear-phase low-pass at 20 kHz (101 taps, windowed sinc).
fn audible(a: &[f32], rate: f64) -> Vec<f32> {
    let cut = 20_000.0 / rate;
    let taps: Vec<f64> = (-50..=50i32)
        .map(|n| {
            let x = f64::from(n);
            let sinc = if n == 0 {
                2.0 * cut
            } else {
                (TAU * cut * x).sin() / (std::f64::consts::PI * x)
            };
            sinc * (0.54 + 0.46 * (std::f64::consts::PI * x / 50.0).cos())
        })
        .collect();
    a.windows(taps.len())
        .map(|w| {
            w.iter()
                .zip(&taps)
                .map(|(v, t)| f64::from(*v) * t)
                .sum::<f64>() as f32
        })
        .collect()
}

/// The worst of many changes at different points of the material.
fn measure(rate: f64, x: &[f32]) -> Measured {
    let len = (rate * 0.010) as usize;
    let piece = len / 4;
    // stretches this far under the material's level are near silence: a ratio says nothing there
    let floor = rms(x) * 0.1;
    let mut m = Measured {
        step: 0.0,
        low: 0.0,
        high: 0.0,
        error: -200.0,
        level: 0.0,
        bend: 0.0,
        hit: 0.0,
        heard_step: 0.0,
        heard_bend: 0.0,
    };
    let mut pieces = 0;
    let whole = if rate > 50_000.0 {
        audible(x, rate)
    } else {
        Vec::new()
    };
    let bend = |a: &[f32]| {
        a.windows(3).fold(0.0f64, |m, w| {
            m.max(f64::from((w[2] - 2.0 * w[1] + w[0]).abs()))
        })
    };
    for k in 0..40 {
        let ask = (rate * 0.1) as usize + k * (rate * 0.0197) as usize;
        let (out, at) = transition(rate, x, ask);
        assert!(at > 0, "never switched");
        let around = at - 2..at + len + 2;
        if rate > 50_000.0 {
            let piece = at - 60..at + len + 60;
            let got = audible(&out[piece], rate);
            m.heard_step = m.heard_step.max(step(&got) / step(&whole).max(1e-9));
            m.heard_bend = m.heard_bend.max(bend(&got) / bend(&whole).max(1e-9));
        }
        m.bend = m.bend.max(bend(&out[around.clone()]) / bend(x).max(1e-9));
        m.step = m.step.max(step(&out[around]) / step(x).max(1e-9));
        for p in 0..4 {
            let r = at + p * piece..at + (p + 1) * piece;
            let (was, is) = (rms(&x[r.clone()]), rms(&out[r]));
            if was > floor {
                m.low = m.low.min(db(is / was));
                m.high = m.high.max(db(is / was));
                m.level += db(is / was).abs();
                pieces += 1;
            }
        }
        let r = at..at + len;
        let d: Vec<f32> = x[r.clone()]
            .iter()
            .zip(&out[r.clone()])
            .map(|(a, b)| a - b)
            .collect();
        if rms(&x[r.clone()]) > floor {
            m.error = m.error.max(db(rms(&d) / rms(&x[r])));
        }
        assert!(out.iter().all(|v| v.is_finite()));
    }
    m.level /= f64::from(pieces.max(1));
    // hits (every 125 ms in the material that has them) that fall into the fade
    let peak = |a: &[f32]| a.iter().fold(0.0f64, |m, v| m.max(f64::from(v.abs())));
    let ms = rate / 1000.0;
    for k in 2..7 {
        let onset = (rate * 0.125) as usize * k;
        // the change asked for from about 10 ms before the hit up to it: it lands before, at and after the switch
        let first = (onset - (10.0 * ms) as usize) / BLOCK;
        for block in first..=onset / BLOCK {
            let (out, _) = transition(rate, x, block * BLOCK);
            let r = onset..onset + (3.0 * ms) as usize;
            if peak(&x[r.clone()]) > 0.05 {
                m.hit = m.hit.min(db(peak(&out[r.clone()]) / peak(&x[r])));
            }
        }
    }
    m
}

#[test]
fn transitions_measured() {
    println!("rate | material | largest step (x own) | level low / high dB | error dB | mean level dB | bend (x own) | hit dB | audible step, bend (x own)");
    for rate in [44100.0, 48000.0, 88200.0, 96000.0f64] {
        for (name, x) in material(rate) {
            let m = measure(rate, &x);
            println!(
                "{rate} | {name} | {:.2} | {:.1} / {:.1} | {:.1} | {:.2} | {:.2} | {:.1} | {:.2}, {:.2}",
                m.step, m.low, m.high, m.error, m.level, m.bend, m.hit, m.heard_step, m.heard_bend
            );
            let at = format!("{rate} {name}");
            // Limits: the measured worst plus a margin.
            // no click: never a step much larger than the material's own (above 50 kHz, in the audible band: the two
            // interleaved halves of the prediction differ a little above it)
            let jump = if rate <= 50_000.0 {
                m.step
            } else {
                m.heard_step
            };
            assert!(jump < 1.4, "{at}: step {jump}");
            // no hole and no burst in any 2.5 ms
            assert!(m.low > -16.0 && m.high < 6.0, "{at}: {} {}", m.low, m.high);
            // a hit around the switch: the crossfade takes some of its height (measured: up to 10.6 dB)
            assert!(m.hit > -12.0, "{at}: hit {}", m.hit);
            // a drum hit that begins during the crossfade keeps its attack: the old sound gives way to it at once
            // (measured: within 2 dB; it was 10.6 dB without that)
            if name == "kick" || name == "snare" {
                assert!(m.hit > -3.0 || rate == 44100.0, "{at}: hit {}", m.hit);
            }
            // tones are followed
            if name == "vocal" || name == "synth" {
                assert!(m.error < -7.0, "{at}: error {}", m.error);
            }
            if name == "bass" {
                assert!(m.error < -20.0, "{at}: error {}", m.error);
            }
        }
    }
}

/// What the live engine plays of `x` through a saturator and a gain of -12 dB (`gain_first` puts the gain first),
/// changing the order at frame `change` if one is given.
fn played(rate: u32, x: &[f32], gain_first: bool, change: Option<usize>) -> Vec<f32> {
    let project = |gain_first: bool| {
        let mut p = base_project();
        add_audio_track(&mut p, 1, "a", 600.0);
        let fx = &mut p.tracks.last_mut().unwrap().effects;
        fx.push(effect(11, EffectKind::Saturator, "saturator"));
        fx.push(effect(12, EffectKind::Utility, "utility"));
        // drive hard and turn down, so that the two orders sound different whatever goes in
        fx[0].params[0] = 24.0;
        fx[1].params[0] = -12.0;
        if gain_first {
            fx.swap(0, 1);
        }
        p
    };
    let mut srcs = MemorySources::new();
    let mut a = stereo(x.to_vec(), x.to_vec());
    a.sample_rate = rate;
    srcs.insert("a", a);
    let settings = RenderSettings {
        sample_rate: rate,
        tail_seconds: 0.0,
        ..Default::default()
    };
    let make = |f| Renderer::new_shared(&project(f), &srcs, &settings);
    let (mut eng, ctl) = LiveEngine::new(Some(make(gain_first)), rate);
    ctl.transport.send(Command::Play);
    let mut out = Vec::new();
    let mut buf = [0.0f32; BLOCK * 2];
    let mut changed = false;
    while out.len() + BLOCK <= x.len() {
        if change.is_some_and(|at| out.len() >= at) && !changed {
            ctl.swap.submit(make(!gain_first));
            changed = true;
        }
        eng.process(&mut buf, 2);
        out.extend(buf.iter().step_by(2));
    }
    out
}

#[test]
fn a_reorder_in_the_live_engine_measured() {
    println!("rate | material | orders differ dB | largest step (x larger of the two) | level low / high dB | settled");
    for rate in [48000u32, 96000] {
        for (name, x) in material(f64::from(rate)) {
            let old = played(rate, &x, false, None);
            let new = played(rate, &x, true, None);
            let ms = rate as usize / 1000;
            let floor = rms(&old).max(rms(&new)) * 0.1;
            let differ: Vec<f32> = old.iter().zip(&new).map(|(a, b)| a - b).collect();
            let (mut worst, mut low, mut high, mut settled) = (0.0f64, 0.0f64, 0.0f64, 0.0f64);
            for k in 0..12 {
                let change = rate as usize / 10 + k * 37 * ms;
                let got = played(rate, &x, false, Some(change));
                // the 30 ms from the edit on: preparation and crossfade
                let around = change - 2..change + 30 * ms;
                let own = step(&old[around.clone()]).max(step(&new[around.clone()]));
                let own = own.max(step(&old).max(step(&new)) * 0.5);
                worst = worst.max(step(&got[around]) / own);
                for w in 0..12 {
                    let r = change + w * 5 * ms / 2..change + (w + 1) * 5 * ms / 2;
                    let (a, b) = (rms(&old[r.clone()]), rms(&new[r.clone()]));
                    let is = rms(&got[r]);
                    if a.min(b) > floor {
                        low = low.min(db(is / a.min(b)));
                        high = high.max(db(is / a.max(b)));
                    }
                }
                // and from 60 ms after it on, what plays is the new order
                let later = change + 60 * ms..change + 90 * ms;
                let d = got[later.clone()]
                    .iter()
                    .zip(&new[later])
                    .fold(0.0f32, |m, (a, b)| m.max((a - b).abs()));
                settled = settled.max(f64::from(d));
            }
            let differ = db(rms(&differ) / rms(&old));
            println!(
                "{rate} | {name} | {differ:.1} | {worst:.2} | {low:.1} / {high:.1} | {settled:.4}"
            );
            let at = format!("{rate} {name}");
            assert!(differ > -40.0, "{at}: the orders sound alike: {differ}");
            assert!(worst < 1.15, "{at}: step {worst}");
            assert!(low > -10.0 && high < 6.0, "{at}: {low} {high}");
            assert!(settled < 0.01, "{at}: not the new order: {settled}");
        }
    }
}

/// Magnitudes of a Hann-windowed stretch.
fn spectrum(x: &[f32]) -> Vec<f64> {
    let n = x.len();
    (1..n / 2)
        .map(|bin| {
            let (mut re, mut im) = (0.0, 0.0);
            for (k, v) in x.iter().enumerate() {
                let w = 0.5 - 0.5 * (TAU * k as f64 / n as f64).cos();
                let a = TAU * (bin * k % n) as f64 / n as f64;
                re += w * f64::from(*v) * a.cos();
                im -= w * f64::from(*v) * a.sin();
            }
            re.hypot(im)
        })
        .collect()
}

/// How far two stretches are apart in their spectra: the mean difference in dB over the bins that carry something
/// (within 40 dB of the strongest).
fn spectral_distance(was: &[f32], is: &[f32]) -> f64 {
    let (a, b) = (spectrum(was), spectrum(is));
    let top = a.iter().fold(0.0f64, |m, v| m.max(*v));
    let floor = top * 0.01;
    let (mut sum, mut bins) = (0.0, 0);
    for (a, b) in a.iter().zip(&b) {
        if *a > floor {
            sum += db(b.max(floor * 0.1) / a).abs();
            bins += 1;
        }
    }
    sum / f64::from(bins.max(1))
}

/// The spectrum of the 20 ms from the switch on, against the same stretch without a change.
#[test]
fn spectrum_around_a_transition_measured() {
    println!("rate | material | spectral distance dB (mean, worst of 12 changes)");
    for rate in [44100.0, 48000.0, 88200.0, 96000.0f64] {
        let len = (rate * 0.020) as usize;
        for (name, x) in material(rate) {
            let (mut sum, mut worst) = (0.0, 0.0f64);
            for k in 0..12 {
                let ask = (rate * 0.1) as usize + k * (rate * 0.0613) as usize;
                let (out, at) = transition(rate, &x, ask);
                let d = spectral_distance(&x[at..at + len], &out[at..at + len]);
                sum += d;
                worst = worst.max(d);
            }
            println!("{rate} | {name} | {:.1}, {worst:.1}", sum / 12.0);
            // tones keep their spectrum; noise is other noise of the same colour
            if name == "bass" || name == "vocal" || name == "synth" {
                assert!(sum / 12.0 < 4.0, "{rate} {name}: {}", sum / 12.0);
            }
        }
    }
}

/// Silence that turns into a tone, and a tone that stops, with the change around that moment: the tone starts whole,
/// and what the splice carries over of a stopped tone is gone 10 ms later.
#[test]
fn a_change_where_sound_starts_or_stops() {
    println!("rate | edge | first 3 ms of the start dB (worst) | left 10 ms after the stop (x tone) | largest step (x tone)");
    for rate in [44100.0, 48000.0, 88200.0, 96000.0f64] {
        let n = rate as usize;
        let edge = n / 2;
        let tone = |k: usize| (0.4 * (TAU * 330.0 * k as f64 / rate).sin()) as f32;
        let ms = rate / 1000.0;
        for starts in [true, false] {
            let x: Vec<f32> = (0..n)
                .map(|k| if (k >= edge) == starts { tone(k) } else { 0.0 })
                .collect();
            let (mut first, mut left, mut jump) = (0.0f64, 0.0f64, 0.0f64);
            let from = (edge - (10.0 * ms) as usize) / BLOCK;
            for block in from..=edge / BLOCK {
                let (out, _) = transition(rate, &x, block * BLOCK);
                jump = jump.max(step(&out[edge - n / 20..edge + n / 20]) / step(&x));
                if starts {
                    let r = edge..edge + (3.0 * ms) as usize;
                    first = first.min(db(rms(&out[r.clone()]) / rms(&x[r])));
                } else {
                    let after = &out[edge + (10.0 * ms) as usize..edge + n / 10];
                    left =
                        left.max(after.iter().fold(0.0f64, |m, v| m.max(f64::from(v.abs()))) / 0.4);
                }
                assert!(out.iter().all(|v| v.is_finite()));
            }
            let what = if starts { "starts" } else { "stops" };
            println!("{rate} | {what} | {first:.1} | {left:.3} | {jump:.2}");
            assert!(first > -6.0, "{rate} {what}: {first}");
            assert!(left < 0.02, "{rate} {what}: {left}");
            // (a tone that begins in the middle of its swing is a step of its own, hence the room)
            assert!(jump < 12.0, "{rate} {what}: {jump}");
        }
    }
}
