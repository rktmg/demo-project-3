//! A long session: minutes of playback while effects are reordered, bypassed, taken out and new ones put in, the
//! transport moves and the engine is restarted at other rates and block sizes, as after a change of device. The output
//! stays finite, and the memory held stops growing.
mod common;
use common::*;
use std::alloc::{GlobalAlloc, Layout, System};
use std::sync::atomic::{AtomicUsize, Ordering::Relaxed};
use yamaar_audio_io::transport::Command;
use yamaar_audio_io::{AudioCallback, LiveControl, LiveEngine};
use yamaar_engine::{MemorySources, RenderSettings, Renderer, Trails};
use yamaar_model::{Effect, EffectKind, Project};

struct Tracking;
static LIVE: AtomicUsize = AtomicUsize::new(0);

unsafe impl GlobalAlloc for Tracking {
    unsafe fn alloc(&self, l: Layout) -> *mut u8 {
        LIVE.fetch_add(l.size(), Relaxed);
        System.alloc(l)
    }
    unsafe fn dealloc(&self, p: *mut u8, l: Layout) {
        LIVE.fetch_sub(l.size(), Relaxed);
        System.dealloc(p, l)
    }
}

#[global_allocator]
static ALLOCATOR: Tracking = Tracking;

const TRACKS: i64 = 4;

fn fx(id: i64, kind: EffectKind, tag: &str) -> Effect {
    let mut e = effect(id, kind, tag);
    e.params = yamaar_dsp::params::default_params(tag)
        .unwrap()
        .iter()
        .map(|x| f64::from(*x))
        .collect();
    e
}

fn project() -> (Project, MemorySources) {
    let tone = sine(220.0, 0.1, FS as usize * 4, FS);
    let mut srcs = MemorySources::new();
    srcs.insert("a", stereo(tone.clone(), tone));
    let mut p = base_project();
    for t in 1..=TRACKS {
        add_audio_track(&mut p, t, "a", 8.0);
        let chain = &mut p.tracks.last_mut().unwrap().effects;
        chain.push(fx(t * 100 + 1, EffectKind::Delay, "delay"));
        chain.push(fx(t * 100 + 2, EffectKind::Reverb, "reverb"));
        chain.push(fx(t * 100 + 3, EffectKind::Equalizer, "eq"));
        chain.push(fx(t * 100 + 4, EffectKind::Compressor, "compressor"));
    }
    (p, srcs)
}

/// The `n`-th edit: one of the things a person does to effects.
fn edit(p: &mut Project, n: usize) {
    let t = n % TRACKS as usize;
    let mut with_effects = p.tracks.iter_mut().filter(|t| !t.effects.is_empty());
    let chain = &mut with_effects
        .nth(t)
        .expect("four tracks with effects")
        .effects;
    match n / 4 % 4 {
        0 => chain.rotate_left(1),
        1 => {
            let i = n % chain.len();
            chain[i].bypassed = !chain[i].bypassed;
        }
        2 => {
            // a delay or reverb goes and another, never seen before, comes
            if let Some(i) = chain
                .iter()
                .position(|e| matches!(e.kind, EffectKind::Delay | EffectKind::Reverb))
            {
                let old = chain.remove(i);
                let tag = if old.kind == EffectKind::Delay {
                    "delay"
                } else {
                    "reverb"
                };
                chain.push(fx(10_000 + n as i64, old.kind, tag));
            }
        }
        _ => chain.reverse(),
    }
}

struct Session {
    project: Project,
    srcs: MemorySources,
    trails: Trails,
    engine: LiveEngine,
    ctl: LiveControl,
    rate: u32,
}

fn make(p: &Project, srcs: &MemorySources, trails: &mut Trails, rate: u32) -> Renderer<'static> {
    let settings = RenderSettings {
        sample_rate: rate,
        tail_seconds: 2.0,
        ..Default::default()
    };
    let mut r = Renderer::new_shared(p, srcs, &settings);
    r.add_trails(&trails.follow(p));
    r
}

impl Session {
    fn open(project: Project, srcs: MemorySources, rate: u32) -> Session {
        let mut trails = Trails::default();
        let first = make(&project, &srcs, &mut trails, rate);
        let (engine, ctl) = LiveEngine::new(Some(first), rate);
        ctl.transport.send(Command::LoopStart(0));
        ctl.transport.send(Command::LoopEnd(i64::from(rate) * 3));
        ctl.transport.send(Command::LoopEnabled(true));
        ctl.transport.send(Command::Play);
        Session {
            project,
            srcs,
            trails,
            engine,
            ctl,
            rate,
        }
    }

    fn run(&mut self, blocks: usize, block: usize) {
        let mut out = vec![0.0f32; block * 2];
        for _ in 0..blocks {
            self.engine.process(&mut out, 2);
            assert!(
                out.iter().all(|x| x.is_finite() && x.abs() <= 4.0),
                "bad output"
            );
        }
    }

    /// Edits `from..to`, a quarter of a second of playback after each.
    fn work(&mut self, from: usize, to: usize, block: usize) {
        for n in from..to {
            edit(&mut self.project, n);
            let next = make(&self.project, &self.srcs, &mut self.trails, self.rate);
            self.ctl.swap.submit(next);
            match n % 37 {
                11 => {
                    self.ctl.transport.send(Command::Pause);
                }
                13 => {
                    self.ctl.transport.send(Command::Play);
                }
                23 => {
                    self.ctl.transport.send(Command::Seek(i64::from(self.rate)));
                }
                _ => {}
            }
            self.run(self.rate as usize / 4 / block, block);
        }
    }
}

#[test]
fn minutes_of_edits_and_device_changes_hold_the_memory_steady() {
    let mut held = Vec::new();
    for (round, (rate, block)) in [(48_000, 128), (96_000, 64), (44_100, 512), (48_000, 128)]
        .into_iter()
        .enumerate()
    {
        let (p, srcs) = project();
        let mut s = Session::open(p, srcs, rate);
        s.work(0, 160, block);
        let early = LIVE.load(Relaxed);
        s.work(160, 640, block);
        let late = LIVE.load(Relaxed);
        eprintln!(
            "round {round}: {rate} Hz / {block}: {early} bytes after 160 edits, {late} after 640"
        );
        assert!(
            late < early + early / 5 + (1 << 20),
            "round {round}: {early} -> {late}"
        );
        drop(s);
        held.push(LIVE.load(Relaxed));
    }
    // Tables made once for a rate stay. An engine closed at a rate seen before leaves nothing behind.
    assert!(
        held[3] < held[2] + (1 << 20),
        "memory left behind by closed engines: {held:?}"
    );
}
