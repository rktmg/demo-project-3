//! Real-time safety: the audio-path functions must not allocate. A counting global allocator measures it.
//! (Locks/I/O are excluded by construction: the code under test uses neither; this test only proves the allocation part.)
mod common;
use common::*;
use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::Cell;
use yamaar_core::limits::CHUNK_FRAMES;
use yamaar_dsp::{make_effect, params::default_params, ProcessContext};
use yamaar_engine::{MemorySources, RenderSettings, Renderer};
use yamaar_model::{EffectKind, Track, TrackKind};

struct Counting;
thread_local! {
    static ARMED: Cell<bool> = const { Cell::new(false) };
    static COUNT: Cell<u64> = const { Cell::new(0) };
}

/// Counts one allocation made while armed; the first one of a measurement also
/// prints a backtrace (disarmed meanwhile) so a failure on a platform can be traced.
fn note_alloc(size: usize) {
    COUNT.with(|c| {
        c.set(c.get() + 1);
        if c.get() == 1 {
            ARMED.with(|a| a.set(false));
            eprintln!(
                "first allocation while armed ({size} bytes):\n{}",
                std::backtrace::Backtrace::force_capture()
            );
            ARMED.with(|a| a.set(true));
        }
    });
}

unsafe impl GlobalAlloc for Counting {
    unsafe fn alloc(&self, l: Layout) -> *mut u8 {
        if ARMED.with(|a| a.get()) {
            note_alloc(l.size());
        }
        System.alloc(l)
    }
    unsafe fn dealloc(&self, p: *mut u8, l: Layout) {
        System.dealloc(p, l)
    }
    unsafe fn realloc(&self, p: *mut u8, l: Layout, n: usize) -> *mut u8 {
        if ARMED.with(|a| a.get()) {
            note_alloc(n);
        }
        System.realloc(p, l, n)
    }
}

#[global_allocator]
static A: Counting = Counting;

fn allocations_during(f: impl FnOnce()) -> u64 {
    COUNT.with(|c| c.set(0));
    ARMED.with(|a| a.set(true));
    f();
    ARMED.with(|a| a.set(false));
    COUNT.with(|c| c.get())
}

#[test]
fn every_effect_processes_without_allocating() {
    for tag in ["eq", "compressor", "reverb", "delay"] {
        let mut fx = make_effect(tag).unwrap();
        fx.prepare(48000.0);
        let p = default_params(tag).unwrap();
        let mut l = sine(440.0, 0.5, 1024, FS);
        let mut r = l.clone();
        let (kl, kr) = (l.clone(), l.clone());
        fx.process(&mut l, &mut r, &p, &ProcessContext::default(), None); // warm-up
        let n = allocations_during(|| {
            for _ in 0..200 {
                fx.process(
                    &mut l,
                    &mut r,
                    &p,
                    &ProcessContext { bpm: 133.0 },
                    Some((&kl, &kr)),
                );
            }
            fx.reset();
        });
        assert_eq!(n, 0, "{tag} allocated {n} times in process/reset");
    }
}

#[test]
fn render_chunk_does_not_allocate_with_a_full_graph() {
    let n = 48000;
    let src = sine(220.0, 0.3, n, FS);
    let mut srcs = MemorySources::new();
    srcs.insert("a", stereo(src.clone(), src.clone()));
    let mut p = base_project();
    p.tracks.push(Track::new(50, "Bus", TrackKind::Folder));
    p.tracks.push(Track::new(60, "Ret", TrackKind::Return));
    p.tracks[2]
        .effects
        .push(effect(1, EffectKind::Reverb, "reverb"));
    for id in 1..=4 {
        add_audio_track(&mut p, id, "a", 2.0);
        let t = p.tracks.last_mut().unwrap();
        t.parent_id = if id % 2 == 0 { 50 } else { -1 };
        t.pan = (id as f64 - 2.5) / 2.0;
        t.effects = vec![
            eq_effect(10 + id, |_| {}),
            effect(20 + id, EffectKind::Compressor, "compressor"),
            effect(30 + id, EffectKind::Delay, "delay"),
        ];
        t.sends.push(send(1, 60, 0.3, id % 2 == 0));
    }
    p.tracks[0]
        .effects
        .push(effect(99, EffectKind::Compressor, "compressor"));
    let mut r = Renderer::new(
        &p,
        &srcs,
        &RenderSettings {
            sample_rate: FS,
            tail_seconds: 1.0,
            ..Default::default()
        },
    );
    let (mut ol, mut or) = (vec![0.0f32; CHUNK_FRAMES], vec![0.0f32; CHUNK_FRAMES]);
    r.render_chunk(0, CHUNK_FRAMES, &mut ol, &mut or); // warm-up
    let allocs = allocations_during(|| {
        let mut pos = 1024;
        for _ in 0..40 {
            r.render_chunk(pos, CHUNK_FRAMES, &mut ol, &mut or);
            pos += CHUNK_FRAMES as i64;
        }
        r.render_chunk(pos, 333, &mut ol, &mut or); // odd size
    });
    assert_eq!(allocs, 0, "render_chunk allocated {allocs} times");
    assert!(ol.iter().all(|x| x.is_finite()));
    assert!(
        ol.iter().any(|x| *x != 0.0),
        "something was actually rendered"
    );
}

#[test]
fn render_chunk_does_not_allocate_with_automation() {
    use yamaar_core::{Obj, Value};
    let pt = |beat: f64, v: f64, c: &str| {
        let mut o = Obj::new();
        o.set("beat", Value::Num(beat));
        o.set("value", Value::Num(v));
        o.set("curve", Value::Str(c.into()));
        Value::Obj(o)
    };
    let n = 48000;
    let src = sine(220.0, 0.3, n, FS);
    let mut srcs = MemorySources::new();
    srcs.insert("a", stereo(src.clone(), src));
    let mut p = base_project();
    p.tracks.push(Track::new(60, "Ret", TrackKind::Return));
    add_audio_track(&mut p, 1, "a", 8.0);
    let t = p.tracks.last_mut().unwrap();
    t.raw.set(
        "automation",
        Value::Arr(vec![
            pt(0.0, 0.2, "linear"),
            pt(2.0, 0.9, "smooth"),
            pt(4.0, 0.1, "hold"),
        ]),
    );
    t.raw.set(
        "panAutomation",
        Value::Arr(vec![pt(0.0, 0.0, "linear"), pt(4.0, 1.0, "linear")]),
    );
    let mut s = send(1, 60, 0.3, false);
    s.raw.set(
        "automation",
        Value::Arr(vec![pt(0.0, 0.0, "linear"), pt(4.0, 1.0, "linear")]),
    );
    t.sends.push(s);
    let mut fx = effect(5, EffectKind::Delay, "delay");
    let mut lane = Obj::new();
    lane.set("param", Value::Num(2.0));
    lane.set(
        "points",
        Value::Arr(vec![pt(0.0, 0.0, "linear"), pt(4.0, 1.0, "linear")]),
    );
    fx.raw.set("automation", Value::Arr(vec![Value::Obj(lane)]));
    t.effects.push(fx);
    let mut r = Renderer::new(
        &p,
        &srcs,
        &RenderSettings {
            sample_rate: FS,
            tail_seconds: 1.0,
            ..Default::default()
        },
    );
    let (mut ol, mut or) = (vec![0.0f32; CHUNK_FRAMES], vec![0.0f32; CHUNK_FRAMES]);
    r.render_chunk(0, CHUNK_FRAMES, &mut ol, &mut or);
    let allocs = allocations_during(|| {
        let mut pos = 1024;
        for _ in 0..60 {
            r.render_chunk(pos, CHUNK_FRAMES, &mut ol, &mut or);
            pos += CHUNK_FRAMES as i64;
        }
        r.render_chunk(pos, 333, &mut ol, &mut or);
    });
    assert_eq!(
        allocs, 0,
        "render_chunk with automation allocated {allocs} times"
    );
    assert!(ol.iter().any(|x| *x != 0.0));
}

#[test]
fn render_chunk_does_not_allocate_with_midi_notes() {
    use yamaar_model::{Clip, ClipKind, Note};
    let mut p = base_project();
    p.tracks.push(Track::new(1, "Keys", TrackKind::Midi));
    let mut c = Clip::new_audio(10, 1, "", 0.0, 8.0);
    c.kind = ClipKind::Midi;
    c.notes = (0..24)
        .map(|i| Note {
            id: i,
            pitch: 48 + (i % 12) * 2,
            velocity: 100.0,
            start: i as f64 * 0.25,
            length: 1.0,
            raw: yamaar_core::Obj::new(),
        })
        .collect();
    p.clips.push(c);
    p.tracks[1]
        .effects
        .push(effect(5, EffectKind::Reverb, "reverb"));
    let srcs = MemorySources::new();
    let mut r = Renderer::new(
        &p,
        &srcs,
        &RenderSettings {
            sample_rate: FS,
            tail_seconds: 1.0,
            ..Default::default()
        },
    );
    let (mut ol, mut or) = (vec![0.0f32; CHUNK_FRAMES], vec![0.0f32; CHUNK_FRAMES]);
    r.render_chunk(0, CHUNK_FRAMES, &mut ol, &mut or);
    let allocs = allocations_during(|| {
        let mut pos = 1024;
        for _ in 0..80 {
            r.render_chunk(pos, CHUNK_FRAMES, &mut ol, &mut or);
            pos += CHUNK_FRAMES as i64;
        }
    });
    assert_eq!(
        allocs, 0,
        "render_chunk with MIDI notes allocated {allocs} times"
    );
    assert!(ol.iter().any(|x| *x != 0.0));
}

#[test]
fn live_audio_callback_does_not_allocate_during_any_transport_operation() {
    use yamaar_audio_io::{AudioCallback, Command, LiveEngine};
    use yamaar_model::{Clip, ClipKind, Note};
    let src = sine(220.0, 0.3, 96000, FS);
    let mut srcs = MemorySources::new();
    srcs.insert("a", stereo(src.clone(), src));
    let mut p = base_project();
    p.tracks.push(Track::new(60, "Ret", TrackKind::Return));
    add_audio_track(&mut p, 1, "a", 4.0);
    p.tracks[2].effects = vec![
        eq_effect(1, |_| {}),
        effect(2, EffectKind::Compressor, "compressor"),
        effect(3, EffectKind::Reverb, "reverb"),
    ];
    p.tracks[2].sends.push(send(1, 60, 0.4, false));
    p.tracks.push(Track::new(2, "Keys", TrackKind::Midi));
    let mut c = Clip::new_audio(30, 2, "", 0.0, 4.0);
    c.kind = ClipKind::Midi;
    c.notes = (0..16)
        .map(|i| Note {
            id: i,
            pitch: 50 + i,
            velocity: 100.0,
            start: i as f64 * 0.2,
            length: 0.5,
            raw: yamaar_core::Obj::new(),
        })
        .collect();
    p.clips.push(c);
    let r = Renderer::new_shared(
        &p,
        &srcs,
        &RenderSettings {
            sample_rate: FS,
            tail_seconds: 1.0,
            ..Default::default()
        },
    );
    let (mut eng, ctl) = LiveEngine::new(Some(r), FS);
    let mut buf = vec![0.0f32; 4096 * 2];
    let mut six = vec![0.0f32; 300 * 6];
    eng.process(&mut buf[..512], 2); // warm-up
    ctl.transport.send(Command::LoopStart(10000));
    ctl.transport.send(Command::LoopEnd(40000));
    // On macOS std's pthread-based Mutex allocates lazily on its first lock. The note
    // sender's producer lock lives on the control side (not in the audio callback), so
    // touch it once before measuring, like the transport producer lock above.
    ctl.notes.all_off();
    eng.process(&mut buf[..64], 2);
    let allocs = allocations_during(|| {
        ctl.transport.play();
        for (i, n) in [64usize, 333, 512, 1024, 2048, 4096, 77, 256]
            .iter()
            .cycle()
            .take(120)
            .enumerate()
        {
            match i {
                10 => {
                    ctl.notes.note_on(64, 100);
                    ctl.notes.note_on(67, 90);
                }
                20 => {
                    ctl.transport.pause();
                }
                25 => {
                    ctl.transport.play();
                }
                40 => {
                    ctl.transport.seek(30000);
                }
                50 => {
                    ctl.transport.send(Command::LoopEnabled(true));
                }
                70 => {
                    ctl.notes.all_off();
                    ctl.transport.stop();
                }
                80 => {
                    ctl.transport.play();
                }
                _ => {}
            }
            eng.process(&mut buf[..n * 2], 2);
            let _ = ctl.transport.take_peaks();
            let _ = ctl.transport.audible_position();
        }
        eng.process(&mut six, 6);
    });
    assert_eq!(allocs, 0, "LiveEngine::process allocated {allocs} times");
    assert!(buf.iter().any(|x| *x != 0.0) || ctl.transport.frames_out() > 0);
}

#[test]
fn recorder_capture_does_not_allocate_even_when_it_jumps_and_drops() {
    use yamaar_engine::recorder::{RecordInput, Recorder};
    use yamaar_media::SampleFormat;
    let dir = std::env::temp_dir().join(format!("yamaar-rt-rec-{}", std::process::id()));
    let rec = Recorder::new();
    rec.set_ring_seconds(0.02); // 4096 frames
    rec.set_writer_delay_ms(50); // slow writer: the ring fills and blocks are dropped
    let input = RecordInput {
        track_id: 1,
        left: 0,
        right: Some(1),
        folder: dir.clone(),
        base_name: "rt".into(),
    };
    rec.start(&[input], 2, 48000.0, SampleFormat::Pcm24)
        .unwrap();
    let (a, b) = (vec![0.3f32; 256], vec![-0.3f32; 256]);
    let ins: [&[f32]; 2] = [&a, &b];
    rec.capture(&ins, 0, 256, 0, true); // warm-up
    let n = allocations_during(|| {
        for blk in 0..400i64 {
            // contiguous, a seek every 50 blocks, and a pause every 7th block
            let pos = (blk % 50) * 256 + (blk / 50) * 100_000;
            rec.capture(&ins, 0, 256, pos, blk % 7 != 0);
        }
    });
    assert_eq!(n, 0, "capture allocated {n} times");
    assert!(
        rec.dropped_frames() > 0,
        "the test never exercised the drop path"
    );
    rec.request_stop();
    rec.capture(&ins, 0, 0, 0, false);
    drop(rec);
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn counter_really_counts() {
    let n = allocations_during(|| {
        let v: Vec<u8> = Vec::with_capacity(64);
        std::hint::black_box(&v);
    });
    assert!(
        n >= 1,
        "the measurement itself works (otherwise the zero results above prove nothing)"
    );
}

#[test]
fn input_monitoring_does_not_allocate_stopped_playing_or_when_the_ring_runs_dry() {
    use yamaar_audio_io::{AudioCallback, LiveEngine};
    let srcs = MemorySources::new();
    let mut p = base_project();
    add_audio_track(&mut p, 1, "a", 1.0);
    p.tracks[1].armed = true;
    p.tracks[1].monitor_input = true;
    p.tracks[1].effects = vec![
        eq_effect(1, |_| {}),
        effect(2, EffectKind::Reverb, "reverb"),
    ];
    let mut r = Renderer::new_shared(
        &p,
        &srcs,
        &RenderSettings {
            sample_rate: FS,
            tail_seconds: 1.0,
            ..Default::default()
        },
    );
    p.settings.metronome_on = true;
    r.enable_metronome(&p);
    r.enable_monitoring(&p, 2);
    assert!(r.has_monitoring());
    let (mut eng, ctl) = LiveEngine::new(Some(r), FS);
    ctl.monitor.set_prefill(64);
    let input = vec![0.1f32; 2 * 512];
    let mut buf = vec![0.0f32; 1024 * 2];
    eng.process(&mut buf[..512], 2); // warm-up
    let allocs = allocations_during(|| {
        for i in 0..60 {
            if i % 3 != 2 {
                ctl.monitor.push(&input, 2); // every third period nothing arrives: underrun
            }
            if i == 20 {
                ctl.transport.play();
            }
            if i == 40 {
                ctl.transport.stop();
            }
            eng.process(&mut buf[..(300 + i * 7) * 2], 2);
        }
    });
    assert_eq!(allocs, 0, "monitoring allocated {allocs} times");
    assert!(
        ctl.monitor.stats().underruns > 0,
        "the dry periods were exercised"
    );
}

#[test]
fn live_callback_does_not_allocate_while_a_replaced_renderer_crossfades_out() {
    use yamaar_audio_io::{AudioCallback, LiveEngine};
    let mut srcs = MemorySources::new();
    srcs.insert("a", stereo(vec![0.5; 96000], vec![0.4; 96000]));
    let mk = |vol: f64| {
        let mut p = base_project();
        add_audio_track(&mut p, 1, "a", 4.0);
        p.tracks[1].volume = vol;
        Renderer::new_shared(
            &p,
            &srcs,
            &RenderSettings {
                sample_rate: FS,
                tail_seconds: 0.0,
                ..Default::default()
            },
        )
    };
    let (mut eng, ctl) = LiveEngine::new(Some(mk(1.0)), FS);
    let mut buf = vec![0.0f32; 1024 * 2];
    eng.process(&mut buf[..128], 2);
    ctl.transport.send(yamaar_audio_io::Command::Play);
    eng.process(&mut buf[..256], 2);
    for vol in [0.5, 0.25, 0.75] {
        let r = mk(vol);
        ctl.swap.submit(r); // control side: allocates, outside the measured region
        let allocs = allocations_during(|| {
            for n in [64usize, 100, 333, 512, 77, 256, 1024] {
                eng.process(&mut buf[..n * 2], 2);
            }
        });
        assert_eq!(
            allocs, 0,
            "swap + crossfade to volume {vol} allocated {allocs} times"
        );
    }
}

/// Two renderers played side by side with plug-ins that both drive: on a track, listening to a side-chain, on the Master.
#[test]
fn live_callback_does_not_allocate_while_shared_plugins_are_faded_over() {
    use yamaar_audio_io::{AudioCallback, LiveEngine};
    use yamaar_engine::hosted::{HostBlock, HostedFx, HostedRequest, PluginProvider};
    use yamaar_model::{Effect, EffectKind};

    #[derive(Clone)]
    struct Through(std::sync::Arc<std::sync::atomic::AtomicUsize>);
    impl HostedFx for Through {
        fn process_hosted(&mut self, l: &mut [f32], _: &mut [f32], _: &HostBlock) {
            self.0
                .fetch_add(l.len(), std::sync::atomic::Ordering::Relaxed);
        }
        fn latency_frames(&self) -> u32 {
            0
        }
        fn tail_frames(&self) -> u32 {
            0
        }
        fn reset(&mut self) {}
        fn is_instrument(&self) -> bool {
            false
        }
        fn instance_id(&self) -> usize {
            std::sync::Arc::as_ptr(&self.0) as usize
        }
        fn param_id_at(&self, _: usize) -> Option<u32> {
            None
        }
        fn has_param(&self, _: u32) -> bool {
            false
        }
        fn has_key_input(&self) -> bool {
            true
        }
    }
    struct Rig(Vec<(i64, Through)>);
    impl PluginProvider for Rig {
        fn create(&self, req: &HostedRequest) -> Result<Box<dyn HostedFx>, String> {
            let (_, x) = self.0.iter().find(|(id, _)| *id == req.effect.id).unwrap();
            Ok(Box::new(x.clone()))
        }
    }
    let rig = Rig([101, 102, 103]
        .map(|i| (i, Through(Default::default())))
        .into());
    let mut srcs = MemorySources::new();
    srcs.insert("a", stereo(vec![0.5; 96000], vec![0.4; 96000]));
    let mk = |new_track: bool, places_changed: bool| {
        let mut p = base_project();
        add_audio_track(&mut p, 1, "a", 4.0);
        add_audio_track(&mut p, 2, "a", 4.0);
        let plugin = |id| Effect::new(id, EffectKind::Plugin, Vec::new());
        let mut listening = plugin(101);
        let mut side = yamaar_core::Obj::new();
        side.set("track", yamaar_core::Value::Num(2.0));
        listening
            .raw
            .set("sidechain", yamaar_core::Value::Obj(side));
        let track = |p: &mut yamaar_model::Project, id: i64, e: Effect| {
            p.tracks
                .iter_mut()
                .find(|t| t.id == id)
                .unwrap()
                .effects
                .push(e);
        };
        track(&mut p, 1, listening);
        let (on_two, on_master) = if places_changed {
            (103, 102)
        } else {
            (102, 103)
        };
        track(&mut p, 2, plugin(on_two));
        p.tracks[0].effects.push(plugin(on_master));
        if new_track {
            add_audio_track(&mut p, 3, "a", 4.0);
        }
        Renderer::new_shared_with(
            &p,
            &srcs,
            &RenderSettings {
                sample_rate: FS,
                tail_seconds: 0.0,
                ..Default::default()
            },
            Some(&rig),
        )
    };
    let (mut eng, ctl) = LiveEngine::new(Some(mk(false, false)), FS);
    let mut buf = vec![0.0f32; 1024 * 2];
    ctl.transport.send(yamaar_audio_io::Command::Play);
    eng.process(&mut buf[..256], 2);
    let mut frames = 128;
    // the last two move plug-ins to other places: the engine splices the old sound into the new renderer
    for (new_track, places_changed) in [
        (true, false),
        (false, false),
        (true, false),
        (true, true),
        (false, false),
    ] {
        let r = mk(new_track, places_changed);
        ctl.swap.submit(r);
        let allocs = allocations_during(|| {
            for n in [64usize, 100, 333, 77] {
                eng.process(&mut buf[..n * 2], 2);
                frames += n;
            }
        });
        assert_eq!(allocs, 0, "allocated {allocs} times");
    }
    for (id, x) in &rig.0 {
        let got = x.0.load(std::sync::atomic::Ordering::Relaxed);
        assert_eq!(got, frames, "plug-in {id}");
    }
}

/// Side-chained compressors (a key from another track, a key through a send path), the Tune effect and a track routed to a Return
/// bus: the render path still allocates nothing.
#[test]
fn render_chunk_does_not_allocate_with_sidechain_tune_and_bus_routing() {
    let src = sine(220.0, 0.3, 48000, FS);
    let mut srcs = MemorySources::new();
    srcs.insert("a", stereo(src.clone(), src.clone()));
    let mut p = base_project();
    p.tracks.push(Track::new(60, "Ret", TrackKind::Return));
    for id in 1..=3 {
        add_audio_track(&mut p, id, "a", 2.0);
    }
    let key = |src: i64| {
        let mut o = yamaar_core::Obj::new();
        o.set("track", yamaar_core::Value::Num(src as f64));
        o.set("enabled", yamaar_core::Value::Bool(true));
        o
    };
    for (id, source) in [(2usize, 1i64), (3, 2)] {
        let t = p.tracks.iter_mut().find(|t| t.id == id as i64).unwrap();
        let mut c = effect(40 + id as i64, EffectKind::Compressor, "compressor");
        c.raw.set("sidechain", yamaar_core::Value::Obj(key(source)));
        t.effects.push(c);
        t.effects
            .push(effect(50 + id as i64, EffectKind::Tune, "tune"));
    }
    p.tracks.iter_mut().find(|t| t.id == 1).unwrap().out_insert = 60;
    p.tracks
        .iter_mut()
        .find(|t| t.id == 3)
        .unwrap()
        .sends
        .push(send(1, 60, 0.4, false));
    let mut r = Renderer::new(
        &p,
        &srcs,
        &RenderSettings {
            sample_rate: FS,
            tail_seconds: 1.0,
            ..Default::default()
        },
    );
    let (mut ol, mut or) = (vec![0.0f32; CHUNK_FRAMES], vec![0.0f32; CHUNK_FRAMES]);
    r.render_chunk(0, CHUNK_FRAMES, &mut ol, &mut or);
    let allocs = allocations_during(|| {
        let mut pos = 512;
        for _ in 0..40 {
            r.render_chunk(pos, CHUNK_FRAMES, &mut ol, &mut or);
            pos += CHUNK_FRAMES as i64;
        }
    });
    assert_eq!(allocs, 0, "render_chunk allocated {allocs} times");
    assert!(ol.iter().all(|x| x.is_finite()) && ol.iter().any(|x| *x != 0.0));
}

/// Campaign 8: the macOS input hand-off (`Handoff`) is the one structure a real-time input callback writes into. It is a lock-free
/// ring now: `push` (the device thread) must not allocate whether the ring has room, is full, or has a zero capacity. (Absence of
/// locks is structural: the type has no `Mutex` / `Condvar`; see `handoff.rs`. Priority inversion on a real Mac under load is NOT
/// measured here.)
#[test]
fn the_input_handoff_push_does_not_allocate_with_room_full_or_zero_capacity() {
    use yamaar_audio_io::handoff::{Handoff, Popped};
    let h = Handoff::new(4096);
    let block = [0.25f32; 512];
    let n = allocations_during(|| {
        for _ in 0..16 {
            h.push(&block); // 8 pushes fill it, the rest over-run
        }
    });
    assert_eq!(n, 0, "push allocated {n} time(s)");
    let mut out = vec![0.0f32; 512];
    assert!(matches!(
        h.pop_exact(&mut out, std::time::Duration::from_millis(5)),
        Popped::Filled { dropped } if dropped > 0
    ));
    let zero = Handoff::new(0);
    assert_eq!(allocations_during(|| zero.push(&block)), 0);
}

/// A change of the order of built-in effects (the splice), with everything that moves to the new renderer with it: the
/// effects with their tails, the delay lines of the latency compensation, the built-in synth with a key, both pedals and the
/// wheel, and a second change before the first splice is over.
#[test]
fn live_callback_does_not_allocate_while_the_order_of_effects_changes() {
    use yamaar_audio_io::{AudioCallback, Command, LiveEngine, NoteEvent};
    let mut srcs = MemorySources::new();
    srcs.insert("a", stereo(vec![0.5; 96000], vec![0.4; 96000]));
    let mk = |swapped: bool| {
        let mut p = base_project();
        add_audio_track(&mut p, 1, "a", 4.0);
        let mut keys = Track::new(2, "keys", TrackKind::Midi);
        keys.armed = true;
        keys.effects
            .push(yamaar_model::Effect::new(9, EffectKind::Synth, Vec::new()));
        p.tracks.push(keys);
        let fx = &mut p.tracks[1].effects;
        fx.push(effect(1, EffectKind::Reverb, "reverb"));
        fx.push(effect(2, EffectKind::Delay, "delay"));
        fx.push(effect(3, EffectKind::Compressor, "compressor"));
        if swapped {
            fx.swap(0, 2);
        }
        Renderer::new_shared(
            &p,
            &srcs,
            &RenderSettings {
                sample_rate: FS,
                tail_seconds: 0.0,
                ..Default::default()
            },
        )
    };
    let (mut eng, ctl) = LiveEngine::new(Some(mk(false)), FS);
    let mut buf = vec![0.0f32; 1024 * 2];
    ctl.transport.send(Command::Play);
    for e in [
        NoteEvent::On {
            pitch: 60,
            velocity: 100,
        },
        NoteEvent::Cc {
            channel: 0,
            cc: 64,
            value: 127,
        },
        NoteEvent::Bend {
            channel: 0,
            value: 12000,
        },
    ] {
        ctl.notes.send_to(2, e);
    }
    for _ in 0..16 {
        eng.process(&mut buf, 2);
    }
    for round in 0..6 {
        ctl.swap.submit(mk(round % 2 == 0));
        // (every other change comes while the splice of the one before is still under way)
        // (the blocks of 16 take the preparation of the transition through several callbacks up to the switch)
        let blocks: &[usize] = if round < 3 {
            &[16, 16, 16, 16, 16, 64]
        } else {
            &[64, 333, 1024]
        };
        let allocs = allocations_during(|| {
            for &n in blocks {
                eng.process(&mut buf[..n * 2], 2);
            }
        });
        assert_eq!(allocs, 0, "change {round} allocated {allocs} times");
    }
    ctl.notes.send(NoteEvent::AllOff);
    let allocs = allocations_during(|| eng.process(&mut buf, 2));
    assert_eq!(allocs, 0, "all off allocated {allocs} times");
}

/// Built-in effects that change places or are switched off and on: their state is copied into the new renderer by the
/// audio callback, over many blocks, and none of that allocates.
#[test]
fn live_callback_does_not_allocate_while_effect_state_is_copied_over() {
    use yamaar_audio_io::{AudioCallback, LiveEngine};
    let mut srcs = MemorySources::new();
    srcs.insert("a", stereo(vec![0.2; 96000 * 4], vec![0.1; 96000 * 4]));
    let tags = [
        (EffectKind::Delay, "delay"),
        (EffectKind::Reverb, "reverb"),
        (EffectKind::Equalizer, "eq"),
        (EffectKind::Compressor, "compressor"),
    ];
    let mut p = base_project();
    for t in 1..=4 {
        add_audio_track(&mut p, t, "a", 8.0);
        let fx = &mut p.tracks.last_mut().unwrap().effects;
        for (k, (kind, tag)) in tags.iter().enumerate() {
            fx.push(effect(t * 10 + k as i64, kind.clone(), tag));
        }
        for (k, (kind, tag)) in [
            (EffectKind::Tune, "tune"),
            (EffectKind::Limiter, "limiter"),
            (EffectKind::Chorus, "chorus"),
        ]
        .iter()
        .enumerate()
        {
            let params = default_params(tag)
                .expect("parameters")
                .iter()
                .map(|x| f64::from(*x))
                .collect();
            fx.push(yamaar_model::Effect::new(
                t * 10 + 5 + k as i64,
                kind.clone(),
                params,
            ));
        }
    }
    let settings = RenderSettings {
        sample_rate: FS,
        tail_seconds: 0.0,
        ..Default::default()
    };
    let make = |p: &yamaar_model::Project| Renderer::new_shared(p, &srcs, &settings);
    let (mut eng, ctl) = LiveEngine::new(Some(make(&p)), FS);
    let mut buf = vec![0.0f32; 1024 * 2];
    ctl.transport.send(yamaar_audio_io::Command::Play);
    for _ in 0..FS * 3 / 1024 {
        eng.process(&mut buf, 2);
    }
    for round in 0..6 {
        for t in p.tracks.iter_mut().filter(|t| !t.effects.is_empty()) {
            match round % 3 {
                0 => t.effects.swap(0, 1),
                1 => t.effects.swap(2, 4),
                _ => t.effects[0].bypassed = !t.effects[0].bypassed,
            }
        }
        ctl.swap.submit(make(&p));
        let allocs = allocations_during(|| {
            for n in [32usize, 64, 64, 128, 333].iter().cycle().take(400) {
                eng.process(&mut buf[..n * 2], 2);
            }
        });
        assert_eq!(allocs, 0, "round {round} allocated {allocs} times");
    }
}
