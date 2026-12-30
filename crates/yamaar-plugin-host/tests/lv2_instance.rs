//! LV2 plug-ins through [`HostedInstance`], against our own fixture library (`yamaar-test-plugins/lv2`) loaded in this process.
//! Real `dlopen`, real metadata files; no third-party plug-in. Linux only.
#![cfg(target_os = "linux")]
#![allow(unsafe_code)] // the counting allocator, and one exported function of the fixture
use std::alloc::{GlobalAlloc, System};
use std::cell::Cell;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;
use std::time::{Duration, Instant};
use yamaar_plugin_host::hosted::*;
use yamaar_plugin_host::lv2::class_id;
use yamaar_plugin_host::midi::{MidiEvent, MidiKind};
use yamaar_plugin_host::scan::scan_bundle;

struct Counting;
thread_local! {
    static COUNTING: Cell<bool> = const { Cell::new(false) };
    static ALLOCATIONS: Cell<usize> = const { Cell::new(0) };
}
// SAFETY: forwards to the system allocator.
unsafe impl GlobalAlloc for Counting {
    unsafe fn alloc(&self, l: std::alloc::Layout) -> *mut u8 {
        if COUNTING.try_with(Cell::get).unwrap_or(false) {
            let _ = ALLOCATIONS.try_with(|a| a.set(a.get() + 1));
        }
        System.alloc(l)
    }
    unsafe fn dealloc(&self, p: *mut u8, l: std::alloc::Layout) {
        System.dealloc(p, l)
    }
}
#[global_allocator]
static A: Counting = Counting;

const GAIN: u32 = 4;
const MODE: u32 = 5;
const INVERT: u32 = 6;
const METER: u32 = 7;

fn library() -> &'static Path {
    static B: OnceLock<PathBuf> = OnceLock::new();
    B.get_or_init(|| {
        let out =
            std::env::temp_dir().join(format!("yamaar-lv2-fixture-{}.so", std::process::id()));
        let src =
            Path::new(env!("CARGO_MANIFEST_DIR")).join("../yamaar-test-plugins/lv2/fixture.rs");
        let st = std::process::Command::new(std::env::var("RUSTC").unwrap_or("rustc".into()))
            .args([
                "--crate-type",
                "cdylib",
                "--edition",
                "2021",
                "-O",
                "-A",
                "warnings",
                "-o",
            ])
            .arg(&out)
            .arg(src)
            .status()
            .unwrap();
        assert!(st.success(), "the fixture did not compile");
        out
    })
}

struct Bundle(PathBuf);
impl Bundle {
    fn new(name: &str) -> Bundle {
        let d = std::env::temp_dir().join(format!("yamaar lv2-{}-{name}.lv2", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        let src = Path::new(env!("CARGO_MANIFEST_DIR")).join("../yamaar-test-plugins/lv2");
        for f in ["manifest.ttl", "plugins.ttl"] {
            std::fs::copy(src.join(f), d.join(f)).unwrap();
        }
        std::fs::copy(library(), d.join("fixture.so")).unwrap();
        Bundle(d)
    }
    fn open(&self, which: &str) -> Result<Box<dyn HostedInstance>, String> {
        open(&self.0, &class_id(&format!("urn:yamaar:test:{which}")))
    }
    fn ready(&self, which: &str) -> Box<dyn HostedInstance> {
        let mut i = self.open(which).unwrap();
        i.prepare(&settings(false)).unwrap();
        i
    }
}
impl Drop for Bundle {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn settings(offline: bool) -> ProcessSettings {
    ProcessSettings {
        sample_rate: 48_000.0,
        max_block: 512,
        offline,
    }
}

fn run(i: &mut dyn HostedInstance, input: f32, n: usize, ev: &[MidiEvent]) -> Vec<f32> {
    run_with(i, input, n, ev, Transport::default(), &[])
}
fn run_with(
    i: &mut dyn HostedInstance,
    input: f32,
    n: usize,
    ev: &[MidiEvent],
    transport: Transport,
    key: &[&[f32]],
) -> Vec<f32> {
    let x = vec![input; n];
    let (mut l, mut r) = (vec![9.0; n], vec![9.0; n]);
    let mut out: [&mut [f32]; 2] = [&mut l, &mut r];
    let mut b = Block {
        input: &[&x, &x],
        output: &mut out,
        transport,
    };
    i.process_with_key(&mut b, ev, key).unwrap();
    assert_eq!(l, r);
    l
}

#[test]
fn a_bundle_is_listed_from_its_text_without_running_its_code() {
    let b = Bundle::new("list");
    std::fs::write(b.0.join("fixture.so"), "not a library").unwrap();
    let v = scan_bundle(&b.0).unwrap();
    let mut names: Vec<_> = v.iter().map(|p| p.name.as_str()).collect();
    names.sort_unstable();
    assert_eq!(names.len(), 5);
    assert!(
        names.contains(&"YamAar LV2 Magic"),
        "listed, though it cannot run"
    );
    let g = v.iter().find(|p| p.name == "YamAar LV2 Gain").unwrap();
    assert_eq!(
        (
            g.vendor.as_str(),
            g.version.as_str(),
            g.sub_categories.as_str(),
            g.is_instrument
        ),
        ("YamAar", "1.2", "Amplifier", false)
    );
    assert!(v
        .iter()
        .any(|p| p.name.ends_with("Synth") && p.is_instrument));
    // the library is looked at only when the plug-in is opened, and what is wrong with it is said
    assert!(b.open("gain").err().unwrap().contains("fixture.so"));
}

#[test]
fn a_plugin_that_needs_an_unknown_feature_is_refused_before_its_code_runs() {
    let b = Bundle::new("magic");
    std::fs::remove_file(b.0.join("fixture.so")).unwrap();
    let e = b.open("magic").err().unwrap();
    assert!(
        e.contains("urn:yamaar:test:unicorn") && e.contains("YamAar LV2 Magic"),
        "{e}"
    );
    assert!(open(&b.0, &[1; 16])
        .err()
        .unwrap()
        .contains("not in the bundle"));
}

#[test]
fn parameters_have_ranges_steps_labels_and_read_only_meters() {
    let b = Bundle::new("params");
    let mut i = b.ready("gain");
    let ids: Vec<u32> = i.parameters().iter().map(|p| p.id).collect();
    assert_eq!(ids, [GAIN, MODE, INVERT, METER]);
    let p = |i: &dyn HostedInstance, id: u32| {
        i.parameters().iter().find(|p| p.id == id).unwrap().clone()
    };
    assert_eq!(p(&*i, GAIN).default_normalized, 0.25);
    assert_eq!((p(&*i, MODE).step_count, p(&*i, INVERT).step_count), (2, 1));
    assert!(p(&*i, METER).read_only() && !p(&*i, GAIN).read_only() && p(&*i, GAIN).can_automate());
    for (n, label) in [(0.0, "Off"), (0.5, "Soft"), (1.0, "Hard")] {
        assert_eq!(i.value_string(MODE, n).as_deref(), Some(label));
    }
    assert_eq!(i.value_string(GAIN, 0.75).as_deref(), Some("1.50"));
    assert_eq!(i.value_string(INVERT, 1.0).as_deref(), Some("On"));
    assert!(i.set_normalized(METER, 0.5).is_err() && i.set_normalized(99, 0.5).is_err());
    assert_eq!(run(&mut *i, 0.5, 64, &[])[63], 0.25);
    i.set_normalized(GAIN, 0.5).unwrap();
    i.set_normalized(INVERT, 1.0).unwrap();
    assert_eq!(
        run(&mut *i, 0.5, 64, &[])[0],
        -0.5,
        "from the first frame of the next block"
    );
    assert_eq!(i.get_normalized(GAIN), Some(0.5));
    // the meter comes back as an edit of the plug-in
    let mut seen = None;
    i.param_handle()
        .poll_plugin_edits(|id, v| seen = Some((id, v)));
    assert_eq!(seen, Some((METER, 0.5)));
}

#[test]
fn automation_is_applied_inside_the_block() {
    let b = Bundle::new("points");
    let mut i = b.ready("gain");
    i.param_handle().set_normalized(GAIN, 0.0); // automation of the same block wins
    for (at, v) in [(0, 0.5), (130, 1.0), (300, 0.0)] {
        assert!(i.queue_param_point(GAIN, at, v));
    }
    let out = run(&mut *i, 1.0, 512, &[]);
    for (at, want) in [
        (0, 1.0),
        (127, 1.0),
        (128, 2.0),
        (287, 2.0),
        (288, 0.0),
        (511, 0.0),
    ] {
        assert_eq!(out[at], want, "frame {at}");
    }
    assert!(!i.queue_param_point(GAIN, 512, 0.5), "outside the block");
    assert_eq!(run(&mut *i, 1.0, 100, &[])[99], 0.0, "the last point stays");
}

#[test]
fn notes_start_and_end_at_their_frame_and_the_plugins_own_notes_come_back() {
    let b = Bundle::new("notes");
    let mut i = b.ready("synth");
    let on = [
        MidiEvent::note_on(100, 3, 60, 90),
        MidiEvent::note_off(300, 3, 60),
    ];
    let out = run(&mut *i, 0.0, 512, &on);
    let sounds: Vec<usize> = (0..512).filter(|f| out[*f] != 0.0).collect();
    assert_eq!((sounds[0], *sounds.last().unwrap()), (100, 299));
    let back: Vec<_> = i.output_events().to_vec();
    assert_eq!(
        back,
        [
            MidiEvent::note_on(100, 3, 67, 90),
            MidiEvent::note_off(300, 3, 67)
        ]
    );
    run(
        &mut *i,
        0.0,
        64,
        &[
            MidiEvent::note_on(0, 0, 50, 1),
            MidiEvent::note_on(0, 1, 51, 1),
        ],
    );
    assert_eq!(i.sounding_notes(), 2);
    let all = MidiEvent {
        offset: 0,
        channel: 0,
        kind: MidiKind::AllNotesOff,
    };
    assert!(run(&mut *i, 0.0, 64, &[all]).iter().all(|x| *x == 0.0));
    assert_eq!(i.sounding_notes(), 0);
}

#[test]
fn the_tempo_reaches_the_plugin_and_again_when_it_changes() {
    let b = Bundle::new("tempo");
    let mut i = b.ready("synth");
    let mut t = Transport {
        playing: true,
        tempo: 100.0,
        ..Transport::default()
    };
    let tempo = |i: &dyn HostedInstance| (i.get_normalized(3).unwrap() * 400.0).round();
    run_with(&mut *i, 0.0, 256, &[], t, &[]);
    assert_eq!(tempo(&*i), 100.0);
    t.position_frames = 256;
    t.tempo = 172.0;
    run_with(&mut *i, 0.0, 256, &[], t, &[]);
    assert_eq!(tempo(&*i), 172.0);
}

#[test]
fn the_side_chain_is_connected_only_when_asked_for() {
    let b = Bundle::new("key");
    let mut i = b.open("duck").unwrap();
    i.set_sidechain(true);
    let l = i.prepare(&settings(false)).unwrap();
    assert_eq!(
        (l.in_channels, l.out_channels, l.key_channels, l.key_capable),
        (1, 1, 1, true)
    );
    let key = [0.5f32; 64];
    let t = Transport::default();
    assert_eq!(run_with(&mut *i, 0.5, 64, &[], t, &[&key, &key])[0], 0.0);
    assert_eq!(
        run_with(&mut *i, 0.5, 64, &[], t, &[])[0],
        0.5,
        "no key = a silent key"
    );
    i.set_sidechain(false);
    let l = i.prepare(&settings(false)).unwrap();
    assert_eq!((l.key_channels, l.key_capable), (0, true));
    assert_eq!(run_with(&mut *i, 0.5, 64, &[], t, &[&key, &key])[0], 0.5);
}

#[test]
fn work_is_done_beside_the_audio_live_and_within_the_block_in_a_render() {
    let b = Bundle::new("work");
    let answers = |i: &dyn HostedInstance| (i.get_normalized(2).unwrap() * 100.0).round();
    let mut i = b.ready("works");
    let t = Instant::now();
    while answers(&*i) < 5.0 {
        run(&mut *i, 0.0, 64, &[]);
        std::thread::sleep(Duration::from_millis(1));
        assert!(t.elapsed() < Duration::from_secs(5), "no answer came back");
    }
    // a render: always the same
    for _ in 0..2 {
        let mut i = b.open("works").unwrap();
        let l = i.prepare(&settings(true)).unwrap();
        assert_eq!(l.latency, 64, "known before the first block");
        for k in 0..10 {
            run(&mut *i, 0.0, 64, &[]);
            assert_eq!(answers(&*i), f64::from(k), "block {k}");
        }
    }
}

#[test]
fn settings_survive_a_new_instance_another_rate_and_carry_uris_as_text() {
    let b = Bundle::new("state");
    let mut i = b.ready("gain");
    i.set_normalized(GAIN, 0.9).unwrap();
    // nothing was processed: the value is saved all the same
    let s = i.save_state().unwrap();
    let text = String::from_utf8_lossy(&s.component).into_owned();
    assert!(
        text.contains("n=5"),
        "the default state of the description was applied"
    );
    assert!(text.contains("urn:yamaar:test:Thing") && text.contains("atom#Int"));
    let mut j = b.open("gain").unwrap();
    j.load_state(&s).unwrap(); // before it is prepared
    j.prepare(&settings(false)).unwrap();
    assert!((j.get_normalized(GAIN).unwrap() - 0.9).abs() < 1e-6);
    assert_eq!(j.save_state().unwrap(), s);
    assert!((run(&mut *j, 0.5, 8, &[])[0] - 0.9).abs() < 1e-6);
    j.param_handle().set_normalized(GAIN, 0.2); // waiting while it is made anew
    j.prepare(&ProcessSettings {
        sample_rate: 96_000.0,
        ..settings(false)
    })
    .unwrap();
    assert!((run(&mut *j, 0.5, 8, &[])[0] - 0.2).abs() < 1e-6);
    // refused, and nothing changed
    let mut other = s.clone();
    other.class_id[0] ^= 1;
    assert!(j.load_state(&other).is_err());
    let mut damaged = s.clone();
    damaged.component.truncate(20);
    assert!(j.load_state(&damaged).unwrap_err().contains("damaged"));
    assert!((run(&mut *j, 0.5, 8, &[])[0] - 0.2).abs() < 1e-6);
}

/// "Error" from a plug-in that has nothing beyond its ports means "nothing"; from one that has more it is an error, because
/// taking it for "nothing" would lose settings.
#[test]
fn an_error_while_saving_is_only_passed_over_when_there_is_nothing_to_lose() {
    let b = Bundle::new("no-state");
    let trip = PathBuf::from(format!("{}.trip", b.0.display()));
    let mut gain = b.ready("gain");
    std::fs::write(&trip, "no-state").unwrap();
    let mut i = b.ready("duck");
    let s = i.save_state().unwrap();
    let mut j = b.ready("duck");
    j.load_state(&s).unwrap();
    assert_eq!(j.save_state().unwrap(), s);
    // `gain` was given settings when it was made (the default state of its description)
    let e = gain.save_state().unwrap_err();
    assert!(e.contains("could not save"), "{e}");
    // and one that stored something once has something to lose
    std::fs::write(&trip, "").unwrap();
    i.save_state().unwrap();
    std::fs::write(&trip, "no-state").unwrap();
    let e = i.save_state().unwrap_err();
    std::fs::remove_file(&trip).unwrap();
    assert!(e.contains("could not save"), "{e}");
}

#[test]
fn a_block_that_is_not_a_number_becomes_silence_and_a_problem() {
    let b = Bundle::new("nan");
    let trip = PathBuf::from(format!("{}.trip", b.0.display()));
    let mut i = b.ready("gain");
    std::fs::write(&trip, "nan").unwrap();
    let x = [0.5f32; 32];
    let (mut l, mut r) = ([9.0f32; 32], [9.0f32; 32]);
    let mut out: [&mut [f32]; 2] = [&mut l, &mut r];
    let mut blk = Block {
        input: &[&x, &x],
        output: &mut out,
        transport: Transport::default(),
    };
    let e = i.process_with_key(&mut blk, &[], &[]);
    std::fs::remove_file(&trip).unwrap();
    assert_eq!(e, Err(ProcessError::BadOutput));
    assert_eq!((l, r), ([0.0; 32], [0.0; 32]));
    assert!(i.take_problem() && !i.take_problem());
    assert_eq!(run(&mut *i, 0.5, 32, &[])[0], 0.25, "it goes on");
}

/// Notes, points out of order (more than a sort does in place without being told), the transport, scheduled work, values from
/// the application: nothing of it allocates on the thread that runs the audio.
#[test]
fn processing_allocates_nothing() {
    let b = Bundle::new("alloc");
    let mut all = [b.ready("gain"), b.ready("synth"), b.ready("works")];
    let x = [0.25f32; 512];
    let (mut l, mut r) = ([0.0f32; 512], [0.0f32; 512]);
    let ev = [
        MidiEvent::note_on(3, 0, 60, 90),
        MidiEvent::note_off(400, 0, 60),
    ];
    // the fixture itself reads a file in every block of `gain` (its trip wire), so that one is counted against its own cost
    let mut cost = [0usize; 3];
    for round in 0..4 {
        for (k, i) in all.iter_mut().enumerate() {
            let points = if k == 0 { round * 60 } else { 0 };
            i.param_handle().set_normalized(GAIN, 0.4);
            COUNTING.set(true);
            ALLOCATIONS.set(0);
            for p in 0..points {
                assert!(i.queue_param_point(GAIN, 31 - p % 32, 0.5));
            }
            let mut blk = Block {
                input: &[&x, &x],
                output: &mut [&mut l, &mut r],
                transport: Transport {
                    playing: true,
                    position_frames: round as i64 * 1000,
                    ..Transport::default()
                },
            };
            let done = i.process_with_key(&mut blk, &ev, &[]);
            COUNTING.set(false);
            done.unwrap();
            if round == 0 {
                cost[k] = ALLOCATIONS.get();
            }
            assert_eq!(ALLOCATIONS.get(), cost[k], "plug-in {k}, round {round}");
        }
    }
    assert_eq!(cost[1..], [0, 0]);
}

/// The plug-in's own window, on whatever display there is (`xvfb-run`): values travel both ways while it is open.
#[test]
fn the_plugins_window_shows_values_and_changes_them() {
    let b = Bundle::new("window");
    let e = b
        .ready("synth")
        .editor_source()
        .expect("it has a window")
        .create()
        .err()
        .unwrap();
    assert!(
        e.contains("Gtk3UI") && e.contains("X11UI is supported"),
        "{e}"
    );
    assert!(b.ready("duck").editor_source().is_none());
    if std::env::var_os("DISPLAY").is_none() {
        eprintln!("no display: the rest of this test needs xvfb-run");
        return;
    }
    let mut i = b.ready("gain");
    i.set_normalized(GAIN, 0.4).unwrap();
    let source = i.editor_source().unwrap();
    let lib = yamaar_plugin_host::dl::Library::open(&b.0.join("fixture.so")).unwrap();
    // SAFETY: the fixture's own exported counter.
    let stat: extern "C" fn(u32) -> u64 =
        unsafe { std::mem::transmute(lib.symbol("yamaar_lv2_ui")) };
    let mut ed = yamaar_plugin_host::editor::OpenEditor::open(&*source, "Gain").unwrap();
    assert_eq!(
        (stat(0), ed.info().1),
        (1, (240, 130)),
        "the size it asked for"
    );
    assert_eq!(
        f32::from_bits(stat(1) as u32),
        0.8,
        "it shows the value from the start"
    );
    let t = Instant::now();
    while stat(2) < 3 {
        assert!(ed.step(Duration::from_millis(5)) && t.elapsed() < Duration::from_secs(5));
    }
    // what it set reaches the application and the sound
    let mut seen = Vec::new();
    i.param_handle()
        .poll_plugin_edits(|id, v| seen.push((id, v)));
    assert_eq!(seen, [(GAIN, 0.625)]);
    assert_eq!(run(&mut *i, 0.5, 16, &[])[0], 0.625);
    // what the application and the plug-in change shows in the window
    i.param_handle().set_normalized(GAIN, 0.1);
    run(&mut *i, 0.5, 16, &[]);
    let t = Instant::now();
    while stat(4) == 0 || f32::from_bits(stat(1) as u32) != 0.2 {
        assert!(ed.step(Duration::from_millis(5)) && t.elapsed() < Duration::from_secs(5));
    }
    drop(ed);
    assert_eq!(stat(0), 0, "taken down");
    assert_eq!(run(&mut *i, 0.5, 16, &[])[0], 0.1);
}
