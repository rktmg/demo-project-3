//! Times the audio callback while the order of effects changes. It measures and prints; a time limit would depend on the
//! machine, so none is asserted here. (The bound on the splice's work per block is asserted in `splice.rs`.)
//!
//! For each callback: the wall time, and on Linux also the CPU time of the thread, the page faults it took and whether
//! the system took the processor away meanwhile. A callback is late by wall time. To tell the engine's own work from the
//! machine's interruptions, the table also gives how many late ones were late by CPU time too, and the "repeatable"
//! worst: for each position after a change (first callback, second, ...) the median CPU time over all the changes, and of
//! those the largest. Noise that hits now and then does not move a median; work that is done at every change does.
//!
//! Nine kinds of change are timed (each is made and then undone, in turn). `copy`: two built-in effects change places on one track, so their state is copied into
//! the new renderer. `copy all`: the same on every track at once. `plugins`: two plug-ins change places (stand-ins that
//! pass the sound on). `remove`,
//! `replace`, `bypass`: two plug-ins on every track, and on every track at once the first of them is removed, swapped for
//! another or bypassed, and then put back. `mixed`: on every track at once, built-in effects and two plug-ins change
//! places with each other. `warm` and `warm-end` are changes with second instances, `warm-end` with only the two
//! plug-ins at the end of each chain changing places. Beside each row a *control* runs as many callbacks of plain
//! arithmetic of the row's usual length, with no engine at all: what it is late by is the machine's doing.
//!
//! `cargo test --release -p yamaar-tests --test callback_timing -- --ignored --nocapture`
//! `YAMAAR_TIMING_TRIALS` sets the number of changes per combination (default 100), `YAMAAR_TIMING_ONLY` picks
//! combinations, e.g. `8:88200:32,8:96000:32`. Run it under `chrt -f 80 taskset -c 1` (needs the right to) to keep other
//! processes off the processor.

mod common;

use common::*;
use std::time::Instant;
use yamaar_audio_io::{AudioCallback, Command, LiveEngine};
use yamaar_engine::hosted::{HostBlock, HostedFx, HostedRequest, PluginProvider};
use yamaar_engine::{MemorySources, RenderSettings, Renderer};
use yamaar_model::{Effect, EffectKind, Project};

/// A stand-in that passes the sound on and, like a real one, is run on for a tail when it is taken out.
struct Pass(usize);
impl HostedFx for Pass {
    fn process_hosted(&mut self, _: &mut [f32], _: &mut [f32], _: &HostBlock) {}
    fn is_instrument(&self) -> bool {
        false
    }
    fn latency_frames(&self) -> u32 {
        0
    }
    fn tail_frames(&self) -> u32 {
        0
    }
    fn has_param(&self, _: u32) -> bool {
        false
    }
    fn param_id_at(&self, _: usize) -> Option<u32> {
        None
    }
    fn has_key_input(&self) -> bool {
        false
    }
    fn keeps_tail(&self) -> bool {
        true
    }
    fn reset(&mut self) {}
    fn instance_id(&self) -> usize {
        self.0
    }
}

/// The plug-ins, with instance numbers moved up by this much (another number = another instance).
struct Plugins(usize);
impl PluginProvider for Plugins {
    fn create(&self, request: &HostedRequest) -> Result<Box<dyn HostedFx>, String> {
        Ok(Box::new(Pass(self.0 + request.effect.id as usize)))
    }
}

#[derive(Clone, Copy, PartialEq)]
enum Change {
    Copy,
    CopyAll,
    Plugins,
    Remove,
    Replace,
    Bypass,
    /// A built-in effect and two plug-ins change places at once, on every track.
    Mixed,
    /// As `Mixed`, with second instances: the new renderer is run beside the old one until it has warmed, so every
    /// callback of the window runs both.
    Warm,
    /// As `Warm`, but only the two plug-ins change places, behind the four built-in effects: those run once for both.
    WarmEnd,
}

impl Change {
    const ALL: [Change; 9] = [
        Change::Copy,
        Change::CopyAll,
        Change::Plugins,
        Change::Remove,
        Change::Replace,
        Change::Bypass,
        Change::Mixed,
        Change::Warm,
        Change::WarmEnd,
    ];
    fn hosted_on_every_track(self) -> bool {
        matches!(self, Change::Remove | Change::Replace | Change::Bypass)
    }
}

/// What the system says about this thread: CPU time in seconds, page faults served, times it was put off the processor.
#[cfg(target_os = "linux")]
fn usage() -> (f64, i64, i64) {
    #[repr(C)]
    struct Time {
        sec: i64,
        nsec: i64,
    }
    extern "C" {
        fn clock_gettime(clock: i32, t: *mut Time) -> i32;
        fn getrusage(who: i32, usage: *mut [i64; 18]) -> i32;
    }
    const CLOCK_THREAD_CPUTIME_ID: i32 = 3;
    const RUSAGE_THREAD: i32 = 1;
    let (mut t, mut u) = (Time { sec: 0, nsec: 0 }, [0i64; 18]);
    // SAFETY: both get a pointer to memory of the layout the call writes (64-bit Linux)
    unsafe {
        clock_gettime(CLOCK_THREAD_CPUTIME_ID, &mut t);
        getrusage(RUSAGE_THREAD, &mut u);
    }
    // after the two times (four words): minflt is the fifth counter, majflt the sixth, nivcsw the last
    (t.sec as f64 + t.nsec as f64 * 1e-9, u[8] + u[9], u[17])
}

#[cfg(not(target_os = "linux"))]
fn usage() -> (f64, i64, i64) {
    (0.0, 0, 0)
}

#[derive(Clone, Copy)]
struct Call {
    wall: f64,
    cpu: f64,
    faults: i64,
    switched: bool,
}

const RATES: [u32; 3] = [44100, 48000, 96000];
const BUFFERS: [usize; 5] = [32, 64, 128, 256, 512];

/// `tracks` audio tracks, each with a reverb, a delay, an equaliser and a compressor (the first also with two plug-ins for
/// [`Change::Plugins`]); `swapped` changes an order.
fn project(tracks: i64, change: Change, swapped: bool) -> Project {
    let mut p = base_project();
    for id in 1..=tracks {
        add_audio_track(&mut p, id, "a", 600.0);
        let fx = &mut p.tracks.last_mut().unwrap().effects;
        fx.push(effect(id * 10 + 1, EffectKind::Reverb, "reverb"));
        fx.push(effect(id * 10 + 2, EffectKind::Delay, "delay"));
        fx.push(eq_effect(id * 10 + 3, |_| {}));
        fx.push(effect(id * 10 + 4, EffectKind::Compressor, "compressor"));
        if id == 1 && change == Change::Plugins {
            fx.push(Effect::new(15, EffectKind::Plugin, Vec::new()));
            fx.push(Effect::new(16, EffectKind::Plugin, Vec::new()));
        }
        if change.hosted_on_every_track() {
            for n in [5, 6] {
                fx.push(Effect::new(id * 10 + n, EffectKind::Plugin, Vec::new()));
            }
            match change {
                Change::Remove if swapped => {
                    fx.remove(4);
                }
                Change::Replace if swapped => {
                    fx[4] = Effect::new(id * 10 + 7, EffectKind::Plugin, Vec::new());
                }
                Change::Bypass if swapped => fx[4].bypassed = true,
                _ => {}
            }
        }
        if change == Change::WarmEnd {
            for n in [5, 6] {
                fx.push(Effect::new(id * 10 + n, EffectKind::Plugin, Vec::new()));
            }
            if swapped {
                fx.swap(4, 5);
            }
        }
        if matches!(change, Change::Mixed | Change::Warm) {
            for n in [5, 6] {
                fx.push(Effect::new(id * 10 + n, EffectKind::Plugin, Vec::new()));
            }
            if swapped {
                fx.swap(0, 5);
                fx.swap(2, 4);
            }
        }
        if swapped && change == Change::Plugins && id == 1 {
            fx.swap(4, 5);
        }
        if swapped && (change == Change::CopyAll || change == Change::Copy && id == 1) {
            fx.swap(0, 2);
        }
    }
    p
}

fn at(values: impl Iterator<Item = f64>, q: f64) -> f64 {
    let mut v: Vec<f64> = values.collect();
    v.sort_by(f64::total_cmp);
    v[((v.len() - 1) as f64 * q).round() as usize]
}

#[test]
#[ignore = "a measurement, not a check: run it by name"]
fn callback_times_during_changes_of_order() {
    let trials: usize = std::env::var("YAMAAR_TIMING_TRIALS")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(100);
    let only = std::env::var("YAMAAR_TIMING_ONLY").ok();
    println!("times in microseconds");
    println!("tracks rate buffer deadline change | steady: wall p50 p99 max, CPU p99 | change: worst wall per change p50 p99 max | repeatable CPU worst (at block) | change callbacks: wall avg p95 p99 max, CPU avg p95 p99 max | late by wall/by CPU: steady, change | page faults per change, most in a callback | late change callbacks interrupted | control: worst wall, late by wall/by CPU of");
    for tracks in [1i64, 4, 8] {
        for rate in RATES {
            let mut srcs = MemorySources::new();
            let noise: Vec<f32> = (0..rate as usize * 4)
                .map(|k| {
                    (((k as u32).wrapping_mul(2_654_435_761) >> 8) as f32 / 16_777_216.0 - 0.5)
                        * 0.3
                })
                .collect();
            let mut a = stereo(noise.clone(), noise);
            a.sample_rate = rate;
            srcs.insert("a", a);
            let settings = RenderSettings {
                sample_rate: rate,
                tail_seconds: 0.0,
                ..Default::default()
            };
            for (buffer, change) in BUFFERS
                .into_iter()
                .flat_map(|b| Change::ALL.map(|c| (b, c)))
            {
                if tracks == 1 && change == Change::CopyAll {
                    continue;
                }
                let name = format!("{tracks}:{rate}:{buffer}");
                if only
                    .as_ref()
                    .is_some_and(|o| !o.split(',').any(|x| x == name))
                {
                    continue;
                }
                let make = |swapped| {
                    let p = project(tracks, change, swapped);
                    let second = if matches!(change, Change::Warm | Change::WarmEnd) && swapped {
                        1000
                    } else {
                        0
                    };
                    Renderer::new_shared_with(&p, &srcs, &settings, Some(&Plugins(second)))
                };
                let (mut eng, ctl) = LiveEngine::new(Some(make(false)), rate);
                let mut buf = vec![0.0f32; buffer * 2];
                ctl.transport.send(Command::Play);
                ctl.transport.send(Command::LoopStart(0));
                ctl.transport.send(Command::LoopEnd(i64::from(rate)));
                ctl.transport.send(Command::LoopEnabled(true));
                let mut run = |eng: &mut LiveEngine| {
                    let before = usage();
                    let t = Instant::now();
                    eng.process(&mut buf, 2);
                    let wall = t.elapsed().as_secs_f64() * 1e6;
                    let after = usage();
                    Call {
                        wall,
                        cpu: (after.0 - before.0) * 1e6,
                        faults: after.1 - before.1,
                        switched: after.2 > before.2,
                    }
                };
                // 200 ms after each change: longer than it takes to be taken over (state copied) and faded in. With second
                // instances: the whole warm-up of 4 s and the change-over; a tenth of the changes, as each is long.
                let (window, trials) = match change {
                    Change::Warm | Change::WarmEnd => (
                        (rate as usize * 17 / 4).div_ceil(buffer),
                        trials.div_ceil(10),
                    ),
                    _ => ((rate as usize / 5).div_ceil(buffer), trials),
                };
                let deadline = buffer as f64 / f64::from(rate) * 1e6;
                // as many callbacks without a change as with changes, so that the two counts of late ones compare
                let mut steady = Vec::with_capacity(window * trials);
                for _ in 0..window * trials {
                    steady.push(run(&mut eng));
                }
                let mut changes: Vec<Vec<Call>> = Vec::with_capacity(trials);
                for k in 0..trials {
                    ctl.swap.submit(make(k % 2 == 0));
                    let mut calls = Vec::with_capacity(window);
                    let mut warmed = false;
                    for _ in 0..window {
                        calls.push(run(&mut eng));
                        warmed |= ctl.transport.preparing_frames() > 0;
                    }
                    // (the case measures what it says: there was a warm-up, and it ran to its end)
                    let warms = matches!(change, Change::Warm | Change::WarmEnd);
                    assert_eq!(warmed, warms, "change {k}");
                    assert_eq!(ctl.transport.preparing_frames(), 0, "change {k}");
                    changes.push(calls);
                }
                let late = |calls: &mut dyn Iterator<Item = &Call>| {
                    calls.fold((0, 0, 0), |n, c| {
                        let w = c.wall > deadline;
                        (
                            n.0 + usize::from(w),
                            n.1 + usize::from(w && c.cpu > deadline),
                            n.2 + usize::from(w && c.switched),
                        )
                    })
                };
                let s = late(&mut steady.iter());
                let c = late(&mut changes.iter().flatten());
                let (mut repeat, mut block) = (0.0, 0);
                for k in 0..window {
                    let median = at(changes.iter().map(|x| x[k].cpu), 0.5);
                    if median > repeat {
                        (repeat, block) = (median, k);
                    }
                }
                let worst = |q| {
                    at(
                        changes
                            .iter()
                            .map(|x| x.iter().fold(0.0, |m: f64, c| m.max(c.wall))),
                        q,
                    )
                };
                let all = |f: fn(&Call) -> f64| {
                    let v: Vec<f64> = changes.iter().flatten().map(f).collect();
                    let avg = v.iter().sum::<f64>() / v.len() as f64;
                    let q = |q| at(v.iter().copied(), q);
                    format!("{avg:.0} {:.0} {:.0} {:.0}", q(0.95), q(0.99), q(1.0))
                };
                let spread = format!("{}, {}", all(|c| c.wall), all(|c| c.cpu));
                let faults = at(
                    changes
                        .iter()
                        .map(|x| x.iter().map(|c| c.faults).sum::<i64>() as f64),
                    0.5,
                );
                let most_faults = changes
                    .iter()
                    .flatten()
                    .map(|c| c.faults)
                    .max()
                    .unwrap_or(0);
                // the control: the same number of callbacks of arithmetic alone, as long as a usual steady one
                let usual = at(steady.iter().map(|c| c.cpu), 0.5).max(5.0);
                let spin = |n: u64| {
                    let mut x = 1.0f64;
                    for k in 0..n {
                        x = std::hint::black_box(x.mul_add(1.000_000_1, k as f64 * 1e-12));
                    }
                    x
                };
                let t = Instant::now();
                std::hint::black_box(spin(2_000_000));
                let each = t.elapsed().as_secs_f64() * 1e6 / 2_000_000.0;
                let n = (usual / each) as u64;
                let control: Vec<(f64, f64)> = (0..window * trials)
                    .map(|_| {
                        let before = usage();
                        let t = Instant::now();
                        std::hint::black_box(spin(n));
                        let wall = t.elapsed().as_secs_f64() * 1e6;
                        (wall, (usage().0 - before.0) * 1e6)
                    })
                    .collect();
                let control_late = control.iter().filter(|c| c.0 > deadline).count();
                let control_cpu = control
                    .iter()
                    .filter(|c| c.0 > deadline && c.1 > deadline)
                    .count();
                let control_worst = control.iter().fold(0.0f64, |m, c| m.max(c.0));
                let change = match change {
                    Change::Copy => "copy",
                    Change::CopyAll => "copy-all",
                    Change::Plugins => "plugins",
                    Change::Remove => "remove",
                    Change::Replace => "replace",
                    Change::Bypass => "bypass",
                    Change::Mixed => "mixed",
                    Change::Warm => "warm",
                    Change::WarmEnd => "warm-end",
                };
                println!(
                    "{tracks} {rate} {buffer} {deadline:.0} {change} | {:.0} {:.0} {:.0}, {:.0} | {:.0} {:.0} {:.0} | {repeat:.0} ({block}) | {spread} | {}/{}, {}/{} of {} | {faults:.0}, {most_faults} | {}",
                    at(steady.iter().map(|c| c.wall), 0.5),
                    at(steady.iter().map(|c| c.wall), 0.99),
                    at(steady.iter().map(|c| c.wall), 1.0),
                    at(steady.iter().map(|c| c.cpu), 0.99),
                    worst(0.5),
                    worst(0.99),
                    worst(1.0),
                    s.0,
                    s.1,
                    c.0,
                    c.1,
                    window * trials,
                    c.2,
                );
                // where the late ones of a warm-up are, and what steady playing of as much work (twice the tracks, no
                // change) is late by: the second tells the cost of the work itself from anything the warm-up adds
                if change == "warm" {
                    let late_at: Vec<(usize, i64)> = changes
                        .iter()
                        .flat_map(|x| x.iter().enumerate())
                        .filter(|(_, c)| c.wall > deadline)
                        .map(|(k, c)| (k, c.faults))
                        .collect();
                    let early = late_at.iter().filter(|x| x.0 < 16).count();
                    let faulted = late_at.iter().filter(|x| x.1 > 0).count();
                    let p = project(tracks * 2, Change::Warm, false);
                    let twice = Renderer::new_shared_with(&p, &srcs, &settings, Some(&Plugins(0)));
                    let (mut eng, ctl) = LiveEngine::new(Some(twice), rate);
                    ctl.transport.send(Command::Play);
                    ctl.transport.send(Command::LoopStart(0));
                    ctl.transport.send(Command::LoopEnd(i64::from(rate)));
                    ctl.transport.send(Command::LoopEnabled(true));
                    let double: Vec<Call> = (0..window * trials).map(|_| run(&mut eng)).collect();
                    let d = late(&mut double.iter());
                    println!(
                        "    warm {tracks} {rate} {buffer} | late in the first 16 callbacks {early}, with page faults {faulted}, of {} | steady twice the tracks: CPU avg {:.0} p99 {:.0} max {:.0}, late {}/{} of {}",
                        late_at.len(),
                        double.iter().map(|c| c.cpu).sum::<f64>() / double.len() as f64,
                        at(double.iter().map(|c| c.cpu), 0.99),
                        at(double.iter().map(|c| c.cpu), 1.0),
                        d.0,
                        d.1,
                        double.len(),
                    );
                }
                println!(
                    "    control {tracks} {rate} {buffer} {change} | {control_worst:.0} | {control_late}/{control_cpu} of {}",
                    control.len()
                );
            }
        }
    }
}
