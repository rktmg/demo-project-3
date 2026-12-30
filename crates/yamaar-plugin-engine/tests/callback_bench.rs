//! Campaign 9: reproducible measurements of the LIVE audio callback (`LiveEngine::process`, the code the sound card thread runs),
//! block by block, on this machine. For each scenario it reports the duration of every callback (average, p50, p95, p99, max), the
//! block-to-block jitter (|t[i] - t[i-1]|: average, p95, p99, max), how many allocations and de-allocations the callback made, and
//! how many callbacks went over the budget (the length of the block in microseconds).
//!
//! Run it in RELEASE to get meaningful timings (a debug build is 10-50x slower and says nothing about dropouts):
//!   YAMAAR_BENCH_OUT=callback-bench.md cargo test --release -p yamaar-plugin-engine --test callback_bench -- --nocapture
//!
//! What this is NOT: a measurement on a real sound card, on macOS or on Windows (it calls the callback from a test thread),
//! and it says nothing about third-party plug-ins (the plug-ins here are our own fixtures). Locks are not measured (std has no
//! tool for that); `yamaar-tests/tests/rt_lock_audit.rs` is the guard for them.
//! Pass/fail: allocation and de-allocation counts must be ZERO in the steady state; timings are reported, never asserted
//! (they depend on the machine), except that the median callback must be below the block budget.
#![allow(unsafe_code)]
mod common;
use common::*;
use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::Cell;
use std::time::Instant;
use yamaar_audio_io::{AudioCallback, Command, LiveEngine};
use yamaar_engine::Renderer;
use yamaar_model::{EffectKind, Project, Track, TrackKind};

struct Counting;
thread_local! {
    static ARMED: Cell<bool> = const { Cell::new(false) };
    static ALLOCS: Cell<u64> = const { Cell::new(0) };
    static FREES: Cell<u64> = const { Cell::new(0) };
}
// SAFETY: forwards to the system allocator; only counts (on the armed thread).
unsafe impl GlobalAlloc for Counting {
    unsafe fn alloc(&self, l: Layout) -> *mut u8 {
        if ARMED.try_with(|a| a.get()).unwrap_or(false) {
            let _ = ALLOCS.try_with(|c| c.set(c.get() + 1));
        }
        System.alloc(l)
    }
    unsafe fn dealloc(&self, p: *mut u8, l: Layout) {
        if ARMED.try_with(|a| a.get()).unwrap_or(false) {
            let _ = FREES.try_with(|c| c.set(c.get() + 1));
        }
        System.dealloc(p, l)
    }
    unsafe fn realloc(&self, p: *mut u8, l: Layout, n: usize) -> *mut u8 {
        if ARMED.try_with(|a| a.get()).unwrap_or(false) {
            let _ = ALLOCS.try_with(|c| c.set(c.get() + 1));
        }
        System.realloc(p, l, n)
    }
}
#[global_allocator]
static A: Counting = Counting;

const FRAMES: usize = 256;
// a debug build is only checked for allocations (and runs few blocks); release gives the timings
const BLOCKS: usize = if cfg!(debug_assertions) { 200 } else { 4000 };
const WARMUP: usize = if cfg!(debug_assertions) { 20 } else { 300 };

struct Report {
    name: String,
    n: usize,
    avg: f64,
    p50: f64,
    p95: f64,
    p99: f64,
    max: f64,
    j_avg: f64,
    j_p95: f64,
    j_p99: f64,
    j_max: f64,
    over: usize,
    allocs: u64,
    frees: u64,
    budget: f64,
    /// A scenario meant to fit the budget on the machine (the others are stress sizes that are reported, not asserted).
    realtime: bool,
    /// Blocks over budget (wall time) with their thread CPU time.
    spikes: Vec<Spike>,
    cpu_p99: f64,
    cpu_max: f64,
    /// Steal ticks (1/100 s) that accrued during the 4000 timed blocks.
    steal: u64,
}

/// Thread CPU time in microseconds (CLOCK_THREAD_CPUTIME_ID). A block whose wall time far exceeds its CPU time was descheduled by the OS
/// (noise); a block whose CPU time is as long as its wall time really computed that long (an engine spike). Linux only.
#[cfg(target_os = "linux")]
fn thread_cpu_us() -> f64 {
    #[repr(C)]
    struct Ts {
        s: i64,
        ns: i64,
    }
    extern "C" {
        fn clock_gettime(id: i32, ts: *mut Ts) -> i32;
    }
    let mut ts = Ts { s: 0, ns: 0 };
    // SAFETY: a valid out pointer; CLOCK_THREAD_CPUTIME_ID is 3 on Linux.
    unsafe { clock_gettime(3, &mut ts) };
    ts.s as f64 * 1e6 + ts.ns as f64 / 1e3
}
#[cfg(not(target_os = "linux"))]
fn thread_cpu_us() -> f64 {
    0.0
}

/// Per-thread resource counters (`getrusage(RUSAGE_THREAD)`): involuntary context switches (the OS took the CPU away), voluntary
/// switches (the thread blocked), minor / major page faults. Their change across one block tells WHY a block was slow.
#[derive(Clone, Copy, Default)]
struct Rusage {
    nivcsw: i64,
    nvcsw: i64,
    minflt: i64,
    majflt: i64,
}
#[cfg(target_os = "linux")]
fn rusage_thread() -> Rusage {
    #[repr(C)]
    struct Tv {
        s: i64,
        us: i64,
    }
    #[repr(C)]
    struct Ru {
        utime: Tv,
        stime: Tv,
        maxrss: i64,
        ixrss: i64,
        idrss: i64,
        isrss: i64,
        minflt: i64,
        majflt: i64,
        nswap: i64,
        inblock: i64,
        oublock: i64,
        msgsnd: i64,
        msgrcv: i64,
        nsignals: i64,
        nvcsw: i64,
        nivcsw: i64,
    }
    extern "C" {
        fn getrusage(who: i32, ru: *mut Ru) -> i32;
    }
    // SAFETY: a zeroed plain-old-data struct filled by the kernel; RUSAGE_THREAD is 1 on Linux.
    let mut ru: Ru = unsafe { std::mem::zeroed() };
    unsafe { getrusage(1, &mut ru) };
    Rusage {
        nivcsw: ru.nivcsw,
        nvcsw: ru.nvcsw,
        minflt: ru.minflt,
        majflt: ru.majflt,
    }
}
#[cfg(not(target_os = "linux"))]
fn rusage_thread() -> Rusage {
    Rusage::default()
}

/// Hypervisor steal time in clock ticks (`/proc/stat`, 8th field of the first line), 0 when unknown. A rise during a scenario means
/// the virtual CPU was taken away by the host while the guest saw nothing.
fn steal_ticks() -> u64 {
    std::fs::read_to_string("/proc/stat")
        .ok()
        .and_then(|t| {
            t.lines()
                .next()?
                .split_whitespace()
                .nth(8)?
                .parse::<u64>()
                .ok()
        })
        .unwrap_or(0)
}

/// One block that exceeded the budget: where it was in the run and whether the thread was running or descheduled.
struct Spike {
    idx: usize,
    wall: f64,
    cpu: f64,
    /// Counter changes during this block only.
    nivcsw: i64,
    nvcsw: i64,
    minflt: i64,
    majflt: i64,
}

fn q(sorted: &[f64], f: f64) -> f64 {
    sorted[((sorted.len() - 1) as f64 * f) as usize]
}

fn measure(name: &str, r: Renderer<'static>, realtime: bool) -> Report {
    let (mut eng, ctl) = LiveEngine::new(Some(r), FS);
    ctl.transport.send(Command::Play);
    let mut buf = vec![0.0f32; FRAMES * 2];
    for _ in 0..WARMUP {
        eng.process(&mut buf, 2);
    }
    let mut t = Vec::with_capacity(BLOCKS);
    let mut ru_delta: Vec<Rusage> = Vec::with_capacity(BLOCKS);
    let mut cpu = Vec::with_capacity(BLOCKS); // before ARMED: the harness's own allocation must not be counted
    ALLOCS.with(|c| c.set(0));
    FREES.with(|c| c.set(0));
    let steal0 = steal_ticks();
    ARMED.with(|a| a.set(true));
    for _ in 0..BLOCKS {
        let (c0, r0) = (thread_cpu_us(), rusage_thread());
        let s = Instant::now();
        eng.process(&mut buf, 2);
        t.push(s.elapsed().as_secs_f64() * 1e6);
        let r1 = rusage_thread();
        cpu.push(thread_cpu_us() - c0);
        ru_delta.push(Rusage {
            nivcsw: r1.nivcsw - r0.nivcsw,
            nvcsw: r1.nvcsw - r0.nvcsw,
            minflt: r1.minflt - r0.minflt,
            majflt: r1.majflt - r0.majflt,
        });
    }
    ARMED.with(|a| a.set(false));
    let steal = steal_ticks().saturating_sub(steal0);
    let (allocs, frees) = (ALLOCS.with(|c| c.get()), FREES.with(|c| c.get()));
    let budget = FRAMES as f64 / FS as f64 * 1e6;
    let spikes: Vec<Spike> = t
        .iter()
        .enumerate()
        .filter(|(_, w)| **w > budget)
        .map(|(i, w)| Spike {
            idx: i,
            wall: *w,
            cpu: cpu[i],
            nivcsw: ru_delta[i].nivcsw,
            nvcsw: ru_delta[i].nvcsw,
            minflt: ru_delta[i].minflt,
            majflt: ru_delta[i].majflt,
        })
        .collect();
    let mut cs = cpu.clone();
    cs.sort_by(|a, b| a.total_cmp(b));
    let (cpu_p99, cpu_max) = (q(&cs, 0.99), *cs.last().unwrap());
    let mut jit: Vec<f64> = t.windows(2).map(|w| (w[1] - w[0]).abs()).collect();
    let mut s = t.clone();
    s.sort_by(|a, b| a.total_cmp(b));
    jit.sort_by(|a, b| a.total_cmp(b));
    Report {
        name: name.into(),
        n: t.len(),
        avg: t.iter().sum::<f64>() / t.len() as f64,
        p50: q(&s, 0.50),
        p95: q(&s, 0.95),
        p99: q(&s, 0.99),
        max: *s.last().unwrap(),
        j_avg: jit.iter().sum::<f64>() / jit.len() as f64,
        j_p95: q(&jit, 0.95),
        j_p99: q(&jit, 0.99),
        j_max: *jit.last().unwrap(),
        over: t.iter().filter(|x| **x > budget).count(),
        allocs,
        frees,
        budget,
        realtime,
        spikes,
        cpu_p99,
        cpu_max,
        steal,
    }
}

fn long_sources() -> yamaar_engine::MemorySources {
    let v: Vec<f32> = (0..FS as usize * 40)
        .map(|i| 0.05 * (i as f32 * 0.05).sin())
        .collect();
    sources("a", stereo(v.clone(), v))
}

fn plain(tracks: i64) -> Project {
    let mut p = base_project();
    for t in 1..=tracks {
        let mut tr = Track::new(t, &format!("T{t}"), TrackKind::Audio);
        tr.volume = 0.5;
        p.tracks.push(tr);
        p.clips
            .push(yamaar_model::Clip::new_audio(t, t, "a", 0.0, 80.0));
    }
    p
}

fn builtin_renderer(p: &Project) -> Renderer<'static> {
    Renderer::new_shared(p, &long_sources(), &settings(0.0))
}

#[test]
fn live_callback_report() {
    let mut reports = Vec::new();

    reports.push(measure(
        "32 audio tracks, built-in only",
        builtin_renderer(&plain(32)),
        true,
    ));
    reports.push(measure(
        "STRESS: 1500 audio tracks (3x the former 512-track limit)",
        builtin_renderer(&plain(1500)),
        false,
    ));

    for (tracks, realtime, label) in [
        (
            4i64,
            true,
            "4 tracks x 40 built-in effects each (160 effects; former limit 32 per track)",
        ),
        (
            32i64,
            false,
            "STRESS: 32 tracks x 40 built-in effects each (1280 effects)",
        ),
    ] {
        let mut chained = plain(tracks);
        for t in 1..=tracks {
            for k in 0..40 {
                let kind = [
                    EffectKind::Equalizer,
                    EffectKind::Compressor,
                    EffectKind::Delay,
                    EffectKind::Reverb,
                ][k % 4]
                    .clone();
                yamaar_model::fx::add_effect(
                    &mut chained,
                    yamaar_model::ids::TrackId::new(t).into(),
                    kind.clone(),
                    yamaar_dsp::params::default_params(kind.tag())
                        .unwrap()
                        .iter()
                        .map(|v| *v as f64)
                        .collect(),
                )
                .unwrap();
            }
        }
        reports.push(measure(label, builtin_renderer(&chained), realtime));
    }

    // hosted plug-ins (fixture plug-ins in this process): gain with automation + a latency plug-in on audio, a synth on MIDI
    let (reg, _c) = registry("cbench");
    let mut p = base_project();
    audio_track(&mut p, 1, "a", 80.0);
    audio_track(&mut p, 3, "a", 80.0);
    track_mut(&mut p, 1)
        .effects
        .push(new_fx(&reg, 1, &gain_uid()));
    track_mut(&mut p, 1)
        .effects
        .push(new_fx(&reg, 2, &latency_uid()));
    midi_track(
        &mut p,
        2,
        &[
            (60, 0.0, 1.0),
            (64, 0.5, 1.0),
            (67, 1.0, 1.0),
            (72, 1.5, 0.5),
        ],
    );
    track_mut(&mut p, 2)
        .effects
        .push(new_fx(&reg, 4, &synth_uid()));
    let s = long_sources();
    let r = reg.live_renderer(&p, &s, &settings(0.0));
    assert!(r.warnings.is_empty(), "{:?}", r.warnings);
    reports.push(measure(
        "plug-in loaded (in-process fixtures: gain, latency, synth)",
        r,
        true,
    ));

    let mut md = String::new();
    md.push_str(&format!(
        "# Live callback benchmark ({} build)\n\n{} blocks of {FRAMES} frames at {FS} Hz after {WARMUP} warm-up blocks; budget {:.0} us per block. Times in microseconds.\nThread: a test thread calling `LiveEngine::process` (NOT a sound-card thread). Fixture plug-ins only.\n\n",
        if cfg!(debug_assertions) { "DEBUG - timings are not meaningful" } else { "release" },
        BLOCKS,
        reports[0].budget
    ));
    md.push_str("| scenario | avg | p50 | p95 | p99 | max | jitter avg | jitter p95 | jitter p99 | jitter max | CPU load (avg / budget) | over budget | allocs | frees |\n|---|---|---|---|---|---|---|---|---|---|---|---|---|---|\n");
    for r in &reports {
        md.push_str(&format!(
            "| {} | {:.1} | {:.1} | {:.1} | {:.1} | {:.1} | {:.1} | {:.1} | {:.1} | {:.1} | {:.0} % | {} of {} | {} | {} |\n",
            r.name,
            r.avg,
            r.p50,
            r.p95,
            r.p99,
            r.max,
            r.j_avg,
            r.j_p95,
            r.j_p99,
            r.j_max,
            r.avg / r.budget * 100.0,
            r.over,
            r.n,
            r.allocs,
            r.frees
        ));
    }
    md.push_str("\n## Over-budget blocks: wall time against thread CPU time\nA block with wall >> CPU was descheduled by the OS; wall ~ CPU means the thread really computed that long. `cpu p99` / `cpu max` are over all blocks.\n\n| scenario | cpu p99 | cpu max | over budget | of which descheduled (cpu < 50 % of wall) | of which computed (cpu >= 50 % of wall) | block indexes (first 12) |\n|---|---|---|---|---|---|---|\n");
    for r in &reports {
        let desched = r.spikes.iter().filter(|x| x.cpu < 0.5 * x.wall).count();
        let idx: Vec<String> = r
            .spikes
            .iter()
            .take(12)
            .map(|x| format!("{}:{:.0}/{:.0}", x.idx, x.wall, x.cpu))
            .collect();
        md.push_str(&format!(
            "| {} | {:.1} | {:.1} | {} | {} | {} | {} |\n",
            r.name,
            r.cpu_p99,
            r.cpu_max,
            r.spikes.len(),
            desched,
            r.spikes.len() - desched,
            idx.join(" ")
        ));
    }
    md.push_str("\n## Every over-budget block, with what the OS reported for that block alone\n`nivcsw` = involuntary context switches (the OS took the CPU away), `nvcsw` = voluntary switches (the thread blocked: an engine lock or wait would show here), `minflt` / `majflt` = page faults. Cause: PREEMPTED (nivcsw > 0), BLOCKED (nvcsw > 0), PAGE-FAULT (faults > 0), otherwise COMPUTE-OR-HOST (CPU time ~ wall time and no OS event: the engine really ran, or the hypervisor stole time without telling the guest).\n\n| scenario | block | wall us | cpu us | nivcsw | nvcsw | minflt | majflt | cause |\n|---|---|---|---|---|---|---|---|---|\n");
    for r in &reports {
        if r.steal > 0 {
            md.push_str(&format!(
                "| {} | (whole scenario) | | | | | | | host steal: {} ticks |\n",
                r.name, r.steal
            ));
        }
        for x in &r.spikes {
            let cause = if x.nivcsw > 0 {
                "PREEMPTED"
            } else if x.nvcsw > 0 {
                "BLOCKED"
            } else if x.minflt + x.majflt > 0 {
                "PAGE-FAULT"
            } else {
                "COMPUTE-OR-HOST"
            };
            md.push_str(&format!(
                "| {} | {} | {:.0} | {:.0} | {} | {} | {} | {} | {} |\n",
                r.name, x.idx, x.wall, x.cpu, x.nivcsw, x.nvcsw, x.minflt, x.majflt, cause
            ));
        }
    }
    println!("{md}");
    if let Ok(path) = std::env::var("YAMAAR_BENCH_OUT") {
        std::fs::write(&path, &md).unwrap();
    }
    for r in &reports {
        assert_eq!(
            r.allocs, 0,
            "{}: the callback allocated {} time(s)",
            r.name, r.allocs
        );
        assert_eq!(
            r.frees, 0,
            "{}: the callback freed memory {} time(s)",
            r.name, r.frees
        );
        if !cfg!(debug_assertions) && r.realtime {
            assert!(
                r.avg < r.budget,
                "{}: the average callback exceeds its budget",
                r.name
            );
        }
    }
}
