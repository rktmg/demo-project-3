//! CP08ax: the recorder core (port of the JUCE RecordingTests recorder cases): lock-free capture on a simulated audio
//! thread, background WAV writing, takes, dropouts, file splitting, crash-safe headers, errors.
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering::*};
use std::time::{Duration, Instant};
use yamaar_engine::recorder::*;
use yamaar_media::SampleFormat;

const RATE: f64 = 48000.0;
const PCM24: SampleFormat = SampleFormat::Pcm24;

struct Dir(PathBuf);
impl Dir {
    fn new(tag: &str) -> Dir {
        let d = std::env::temp_dir().join(format!("yamaar-rectest-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        Dir(d)
    }
    fn p(&self, n: &str) -> PathBuf {
        self.0.join(n)
    }
}
impl Drop for Dir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn input(track: u64, left: usize, right: Option<usize>, folder: &Path, base: &str) -> RecordInput {
    RecordInput {
        track_id: track,
        left,
        right,
        folder: folder.to_path_buf(),
        base_name: base.into(),
    }
}

/// A small, strict WAV reader independent of the writer: header sizes are checked against the file.
struct Wav {
    format: u16,
    channels: usize,
    rate: u32,
    bits: u16,
    riff_size: u32,
    file_size: usize,
    data: Vec<Vec<f32>>,
}
impl Wav {
    fn frames(&self) -> usize {
        self.data.first().map_or(0, Vec::len)
    }
}

fn read_wav(path: &Path) -> Option<Wav> {
    let b = std::fs::read(path).ok()?;
    let u32at = |o: usize| u32::from_le_bytes([b[o], b[o + 1], b[o + 2], b[o + 3]]);
    let u16at = |o: usize| u16::from_le_bytes([b[o], b[o + 1]]);
    if b.len() < 12 || &b[0..4] != b"RIFF" || &b[8..12] != b"WAVE" {
        return None;
    }
    let mut w = Wav {
        format: 0,
        channels: 0,
        rate: 0,
        bits: 0,
        riff_size: u32at(4),
        file_size: b.len(),
        data: vec![],
    };
    let mut pos = 12;
    let mut have_fmt = false;
    while pos + 8 <= b.len() {
        let size = u32at(pos + 4) as usize;
        let body = pos + 8;
        match &b[pos..pos + 4] {
            b"fmt " => {
                w.format = u16at(body);
                w.channels = u16at(body + 2) as usize;
                w.rate = u32at(body + 4);
                w.bits = u16at(body + 14);
                have_fmt = true;
            }
            b"data" => {
                if !have_fmt || body + size > b.len() {
                    return None;
                }
                let bps = w.bits as usize / 8;
                let frames = size / (bps * w.channels);
                w.data = vec![vec![0.0; frames]; w.channels];
                for i in 0..frames {
                    for c in 0..w.channels {
                        let o = body + (i * w.channels + c) * bps;
                        w.data[c][i] = match bps {
                            3 => {
                                let s = (((b[o] as i32) << 8)
                                    | ((b[o + 1] as i32) << 16)
                                    | ((b[o + 2] as i32) << 24))
                                    >> 8;
                                s as f32 / 8388607.0
                            }
                            2 => i16::from_le_bytes([b[o], b[o + 1]]) as f32 / 32767.0,
                            _ => f32::from_le_bytes([b[o], b[o + 1], b[o + 2], b[o + 3]]),
                        };
                    }
                }
            }
            _ => {}
        }
        pos = body + size + (size & 1);
    }
    (have_fmt && !w.data.is_empty()).then_some(w)
}

/// The value of the test signal at absolute transport frame `f` of input channel `c`.
fn signal(c: usize, f: i64) -> f32 {
    0.5 * (0.001 * f as f64 * (c + 1) as f64 + c as f64).sin() as f32 + 0.01 * (c + 1) as f32
}

/// `blocks` callbacks of `block` frames; `at(b)` is the transport frame of block b, or -1 = not rolling.
fn run_audio(
    rec: &Recorder,
    num_in: usize,
    blocks: usize,
    block: usize,
    at: impl Fn(usize) -> i64,
    sleep_us: u64,
) {
    let mut buf = vec![vec![0.0f32; block]; num_in];
    for b in 0..blocks {
        let pos = at(b);
        for (c, ch) in buf.iter_mut().enumerate() {
            for (i, v) in ch.iter_mut().enumerate() {
                *v = signal(c, if pos < 0 { 0 } else { pos + i as i64 });
            }
        }
        let refs: Vec<&[f32]> = buf.iter().map(|v| v.as_slice()).collect();
        rec.capture(&refs, 0, block, pos.max(0), pos >= 0);
        if sleep_us > 0 {
            std::thread::sleep(Duration::from_micros(sleep_us));
        }
    }
}

fn wait_idle(rec: &Recorder) -> bool {
    let end = Instant::now() + Duration::from_secs(10);
    while rec.is_busy() {
        if Instant::now() > end {
            return false;
        }
        std::thread::sleep(Duration::from_millis(2));
    }
    true
}

/// Stop as the audio thread sees it: request, then one more callback acknowledges.
fn stop_and_finish(rec: &Recorder) {
    rec.request_stop();
    rec.capture(&[], 0, 0, 0, false);
    assert!(wait_idle(rec));
}

#[test]
fn writes_valid_24_bit_mono_and_stereo_files_with_the_exact_audio() {
    let d = Dir::new("basic");
    let rec = Recorder::new();
    let ins = [
        input(1, 0, None, &d.0, "Vox"),
        input(2, 1, Some(2), &d.0.join("sub"), "Guitar"),
    ];
    rec.start(&ins, 3, RATE, PCM24).unwrap();
    assert!(rec.is_capturing() && rec.is_busy());
    run_audio(&rec, 3, 400, 256, |b| 48000 + b as i64 * 256, 50);
    stop_and_finish(&rec);
    assert!(!rec.is_capturing() && !rec.is_busy());

    let passes = rec.take_finished_passes();
    assert_eq!(passes.len(), 1);
    let p = &passes[0];
    assert_eq!(
        (p.start_frame, p.frames, p.dropped_frames, p.files.len()),
        (48000, 400 * 256, 0, 2)
    );
    assert_eq!(p.files[0].file, d.p("Vox Take 1.wav"));
    assert_eq!(p.files[1].file, d.0.join("sub").join("Guitar Take 1.wav"));
    for f in &p.files {
        assert!(f.error.is_empty() && f.frames == p.frames as u64);
    }
    assert_eq!((p.files[0].channels, p.files[1].channels), (1, 2));
    let mono = read_wav(&p.files[0].file).unwrap();
    let stereo = read_wav(&p.files[1].file).unwrap();
    assert_eq!(
        (mono.format, mono.bits, mono.channels, mono.rate),
        (1, 24, 1, 48000)
    );
    assert_eq!(mono.frames(), p.frames as usize);
    assert_eq!((stereo.channels, stereo.frames()), (2, p.frames as usize));
    assert_eq!(mono.riff_size as usize + 8, mono.file_size); // finished: header sizes match the file
    let mut worst = 0.0f64;
    for i in 0..p.frames {
        let f = 48000 + i;
        let u = i as usize;
        worst = worst
            .max((mono.data[0][u] - signal(0, f)).abs() as f64)
            .max((stereo.data[0][u] - signal(1, f)).abs() as f64)
            .max((stereo.data[1][u] - signal(2, f)).abs() as f64);
    }
    assert!(worst < 1.5 / 8388607.0, "worst {worst}");
    assert!(p.files[0].peak > 0.4 && p.files[0].peak <= 0.52);
}

#[test]
fn takes_are_numbered_and_existing_files_are_never_overwritten() {
    let d = Dir::new("numbers");
    std::fs::write(d.p("Vox Take 2.wav"), "keep me").unwrap();
    let rec = Recorder::new();
    for _ in 0..3 {
        rec.start(&[input(1, 0, None, &d.0, "Vox")], 1, RATE, PCM24)
            .unwrap();
        run_audio(&rec, 1, 10, 128, |b| b as i64 * 128, 0);
        stop_and_finish(&rec);
    }
    let passes = rec.take_finished_passes();
    let names: Vec<_> = passes
        .iter()
        .map(|p| {
            p.files[0]
                .file
                .file_name()
                .unwrap()
                .to_string_lossy()
                .into_owned()
        })
        .collect();
    assert_eq!(
        names,
        ["Vox Take 1.wav", "Vox Take 3.wav", "Vox Take 4.wav"]
    );
    assert_eq!(
        std::fs::read_to_string(d.p("Vox Take 2.wav")).unwrap(),
        "keep me"
    );
}

#[test]
fn a_transport_jump_starts_a_new_take_and_a_pause_does_not() {
    let d = Dir::new("jump");
    let rec = Recorder::new();
    rec.start(&[input(7, 0, None, &d.0, "T")], 1, RATE, PCM24)
        .unwrap();
    // 10 blocks from 0, 5 paused, 10 more continuing, a seek back to 1000 for 4 blocks, a seek to 50000 for 3 blocks
    run_audio(
        &rec,
        1,
        32,
        100,
        |b| match b {
            0..=9 => b as i64 * 100,
            10..=14 => -1,
            15..=24 => (b as i64 - 5) * 100,
            25..=28 => 1000 + (b as i64 - 25) * 100,
            _ => 50000 + (b as i64 - 29) * 100,
        },
        0,
    );
    stop_and_finish(&rec);
    let ps = rec.take_finished_passes();
    assert_eq!(ps.len(), 3);
    assert_eq!((ps[0].start_frame, ps[0].frames), (0, 2000));
    assert_eq!((ps[1].start_frame, ps[1].frames), (1000, 400));
    assert_eq!(
        (ps[2].start_frame, ps[2].frames, ps[2].dropped_frames),
        (50000, 300, 0)
    );
    let w = read_wav(&ps[0].files[0].file).unwrap();
    assert_eq!(w.frames(), 2000);
    // across the pause the audio continues without a gap
    assert!((w.data[0][1000] - signal(0, 1000)).abs() < 1e-6);
    assert!((w.data[0][999] - signal(0, 999)).abs() < 1e-6);
}

#[test]
fn a_slow_disk_drops_blocks_but_the_take_stays_in_time() {
    let d = Dir::new("slow");
    let rec = Recorder::new();
    rec.set_ring_seconds(0.02); // 4096 frames (the minimum)
    rec.set_writer_delay_ms(30);
    rec.start(&[input(1, 0, None, &d.0, "S")], 1, RATE, PCM24)
        .unwrap();
    run_audio(&rec, 1, 100, 256, |b| b as i64 * 256, 0); // far faster than the disk: drops
    rec.set_writer_delay_ms(0);
    std::thread::sleep(Duration::from_millis(100)); // the disk catches up
    run_audio(&rec, 1, 100, 256, |b| (b as i64 + 100) * 256, 1000); // paced: these fit
    stop_and_finish(&rec);
    let ps = rec.take_finished_passes();
    assert_eq!(ps.len(), 1);
    assert!(rec.dropped_frames() > 0);
    let p = &ps[0];
    assert_eq!(p.dropped_frames as u64, rec.dropped_frames()); // every dropped frame is accounted for
    assert_eq!(p.frames, 200 * 256); // the take is as long as the recording
    let w = read_wav(&p.files[0].file).unwrap();
    assert_eq!(w.frames() as i64, p.frames);
    let (mut silent, mut wrong, mut real) = (0i64, 0, 0);
    for i in 0..w.frames() {
        let v = w.data[0][i];
        if v == 0.0 {
            silent += 1;
        } else {
            real += 1;
            if (v - signal(0, p.start_frame + i as i64)).abs() > 1e-6 {
                wrong += 1;
            }
        }
    }
    assert_eq!(wrong, 0); // every kept frame is at its own position
    assert!(real > 0 && silent >= p.dropped_frames);
    let last = w.frames() - 1;
    assert!((w.data[0][last] - signal(0, last as i64)).abs() < 1e-6); // in time after the gap
}

#[test]
fn blocks_dropped_at_the_very_end_keep_the_take_its_length() {
    let d = Dir::new("tail");
    let rec = Recorder::new();
    rec.set_ring_seconds(0.02);
    rec.set_writer_delay_ms(100);
    rec.start(&[input(1, 0, None, &d.0, "E")], 1, RATE, PCM24)
        .unwrap();
    run_audio(&rec, 1, 50, 256, |b| b as i64 * 256, 0); // the last ones do not fit and nothing follows
    rec.set_writer_delay_ms(0);
    stop_and_finish(&rec);
    let ps = rec.take_finished_passes();
    assert_eq!(ps.len(), 1);
    assert!(rec.dropped_frames() > 0);
    assert_eq!(ps[0].frames, 50 * 256);
    assert_eq!(ps[0].dropped_frames as u64, rec.dropped_frames());
}

#[test]
fn contiguous_blocks_need_no_bookkeeping_and_a_late_block_start_is_respected() {
    let d = Dir::new("contiguous");
    let rec = Recorder::new();
    rec.set_writer_delay_ms(200); // the writer stalls: only the ring holds the blocks
    rec.start(&[input(1, 0, None, &d.0, "K")], 1, RATE, PCM24)
        .unwrap();
    run_audio(&rec, 1, 3000, 16, |b| b as i64 * 16, 0);
    assert_eq!(rec.dropped_frames(), 0);
    // a block whose transport frames start later in the device buffer
    let buf: Vec<f32> = (0..256).map(|i| signal(0, 3000 * 16 + i - 100)).collect();
    rec.capture(&[&buf], 100, 156, 3000 * 16, true);
    rec.set_writer_delay_ms(0);
    stop_and_finish(&rec);
    let ps = rec.take_finished_passes();
    assert_eq!(ps.len(), 1);
    assert_eq!(rec.dropped_frames(), 0);
    assert_eq!(ps[0].frames, 3000 * 16 + 156);
    let w = read_wav(&ps[0].files[0].file).unwrap();
    assert_eq!(w.frames() as i64, ps[0].frames);
    assert!((w.data[0][3000 * 16] - signal(0, 3000 * 16)).abs() < 1e-6);
    assert!((w.data[0][3000 * 16 + 155] - signal(0, 3000 * 16 + 155)).abs() < 1e-6);
}

#[test]
fn a_long_take_continues_in_new_files_without_a_gap() {
    let d = Dir::new("split");
    let rec = Recorder::new();
    rec.set_max_frames_per_file(1000);
    rec.start(&[input(1, 0, None, &d.0, "L")], 1, RATE, PCM24)
        .unwrap();
    run_audio(&rec, 1, 25, 100, |b| 500 + b as i64 * 100, 0);
    stop_and_finish(&rec);
    let ps = rec.take_finished_passes();
    assert_eq!(ps.len(), 3);
    assert_eq!((ps[0].start_frame, ps[0].frames), (500, 1000));
    assert_eq!((ps[1].start_frame, ps[1].frames), (1500, 1000));
    assert_eq!((ps[2].start_frame, ps[2].frames), (2500, 500));
    let w = read_wav(&ps[1].files[0].file).unwrap();
    assert_eq!(w.frames(), 1000);
    assert!((w.data[0][0] - signal(0, 1500)).abs() < 1e-6);
}

#[test]
fn files_are_valid_while_recording_so_a_crash_keeps_the_audio() {
    let d = Dir::new("crash");
    let rec = Recorder::new();
    rec.start(&[input(1, 0, None, &d.0, "C")], 1, RATE, PCM24)
        .unwrap();
    run_audio(&rec, 1, 400, 256, |b| b as i64 * 256, 0); // a bit more than 2 s
    let end = Instant::now() + Duration::from_secs(5);
    let mut seen = None;
    while Instant::now() < end {
        if let Some(w) = read_wav(&d.p("C Take 1.wav")) {
            if w.frames() >= 48000 {
                seen = Some(w);
                break;
            }
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    // the recorder is still open here: the header was updated during recording (about once a second)
    let w = seen.expect("the open file never became readable with at least 1 s");
    assert!((w.data[0][40000] - signal(0, 40000)).abs() < 1e-6);
    stop_and_finish(&rec);
}

#[test]
fn recording_refuses_bad_inputs_folders_and_a_second_start() {
    let d = Dir::new("errors");
    let rec = Recorder::new();
    assert!(rec
        .start(&[], 2, RATE, PCM24)
        .unwrap_err()
        .contains("No track"));
    let e = rec
        .start(&[input(1, 4, None, &d.0, "X")], 2, RATE, PCM24)
        .unwrap_err();
    assert!(e.contains("input"), "{e}");
    let e = rec
        .start(&[input(1, 0, Some(2), &d.0, "X")], 2, RATE, PCM24)
        .unwrap_err();
    assert!(e.contains("input"), "{e}");
    std::fs::write(d.p("file"), "x").unwrap();
    let e = rec
        .start(
            &[input(1, 0, None, &d.p("file").join("below"), "X")],
            2,
            RATE,
            PCM24,
        )
        .unwrap_err();
    assert!(e.contains("folder"), "{e}");
    let e = rec
        .start(&[input(1, 0, None, &d.0, "X")], 2, 100.0, PCM24)
        .unwrap_err();
    assert!(e.contains("sample rate"), "{e}");
    rec.start(&[input(1, 0, None, &d.0, "X")], 2, RATE, PCM24)
        .unwrap();
    assert!(rec
        .start(&[input(1, 0, None, &d.0, "X")], 2, RATE, PCM24)
        .is_err()); // still busy
                    // stopped while no audio callback runs (device gone): audio_stopped() finishes it
    rec.request_stop();
    rec.audio_stopped();
    assert!(wait_idle(&rec));
    assert!(rec.take_finished_passes().is_empty()); // nothing captured: no take and no empty file
    assert!(!d.p("X Take 1.wav").exists());
}

#[test]
fn destroying_a_recorder_while_recording_finishes_the_files() {
    let d = Dir::new("destroy");
    {
        let rec = Recorder::new();
        rec.start(&[input(1, 0, None, &d.0, "D")], 1, RATE, PCM24)
            .unwrap();
        run_audio(&rec, 1, 50, 256, |b| b as i64 * 256, 0);
    }
    let w = read_wav(&d.p("D Take 1.wav")).unwrap();
    assert_eq!(w.frames(), 50 * 256);
    assert_eq!(w.riff_size as usize + 8, w.file_size);
}

#[test]
fn when_the_device_stops_while_recording_the_take_is_kept() {
    let d = Dir::new("devstop");
    let rec = Recorder::new();
    rec.start(&[input(1, 0, None, &d.0, "V")], 1, RATE, PCM24)
        .unwrap();
    run_audio(&rec, 1, 20, 128, |b| b as i64 * 128, 0);
    rec.audio_stopped(); // no stop request, no more callbacks
    assert!(wait_idle(&rec));
    let ps = rec.take_finished_passes();
    assert_eq!(ps.len(), 1);
    assert_eq!(ps[0].frames, 20 * 128);
}

#[test]
fn capture_stop_and_live_view_are_thread_safe() {
    let d = Dir::new("threads");
    let rec = Recorder::new();
    for _ in 0..4 {
        rec.start(
            &[
                input(1, 0, Some(1), &d.0, "A"),
                input(2, 2, None, &d.0, "B"),
            ],
            3,
            RATE,
            PCM24,
        )
        .unwrap();
        let run = AtomicBool::new(true);
        let mut seen = 0usize;
        std::thread::scope(|s| {
            s.spawn(|| {
                let (a, b, c) = (vec![0.25f32; 64], vec![-0.5f32; 64], vec![0.75f32; 64]);
                let ins: [&[f32]; 3] = [&a, &b, &c];
                let mut pos = 0i64;
                while run.load(Relaxed) {
                    rec.capture(&ins, 0, 64, pos, true);
                    pos += 64;
                    std::thread::sleep(Duration::from_micros(100));
                }
                for _ in 0..3 {
                    rec.capture(&ins, 0, 64, pos, true); // acknowledges the stop
                }
            });
            // Poll until the first peak shows (a slow runner may start the capture thread late), at most 10 s.
            let end = Instant::now() + Duration::from_secs(10);
            while seen == 0 && Instant::now() < end {
                let live = rec.live_view();
                if live.active && !live.peaks.is_empty() {
                    seen = seen.max(live.peaks[0].len());
                }
                std::thread::sleep(Duration::from_millis(2));
            }
            rec.request_stop();
            assert!(wait_idle(&rec));
            run.store(false, Relaxed);
        });
        assert!(seen > 0);
        let ps = rec.take_finished_passes();
        assert_eq!(ps.len(), 1);
        let wa = read_wav(&ps[0].files[0].file).unwrap();
        let wb = read_wav(&ps[0].files[1].file).unwrap();
        assert_eq!((wa.channels, wb.channels), (2, 1));
        assert_eq!(wa.frames() as i64, ps[0].frames);
        assert!((wa.data[0][5] - 0.25).abs() < 1e-6);
        assert!((wa.data[1][5] + 0.5).abs() < 1e-6);
        assert!((wb.data[0][5] - 0.75).abs() < 1e-6);
    }
}

#[test]
fn the_live_view_reports_peaks_per_256_frames_of_each_input() {
    let d = Dir::new("live");
    let rec = Recorder::new();
    rec.start(
        &[input(5, 0, None, &d.0, "P"), input(6, 1, None, &d.0, "Q")],
        2,
        RATE,
        PCM24,
    )
    .unwrap();
    let mut loud = vec![0.1f32; 1024];
    loud[600] = 2.0; // clamps to 1
    loud[700] = f32::NAN; // counts as 0
    let quiet = vec![0.2f32; 1024];
    rec.capture(&[&loud, &quiet], 0, 1024, 100, true);
    let end = Instant::now() + Duration::from_secs(5);
    let mut live = rec.live_view();
    while live.peaks[0].len() < 4 && Instant::now() < end {
        std::thread::sleep(Duration::from_millis(5));
        live = rec.live_view();
    }
    assert!(live.active);
    assert_eq!(
        (live.start_frame, live.track_ids.clone()),
        (100, vec![5, 6])
    );
    assert_eq!(live.frames, 1024);
    assert!((live.peaks[0][0] - 0.1).abs() < 1e-6 && (live.peaks[0][1] - 0.1).abs() < 1e-6);
    assert_eq!(live.peaks[0][2], 1.0); // frames 512..768 hold the 2.0
    assert!((live.peaks[1][3] - 0.2).abs() < 1e-6);
    stop_and_finish(&rec);
    assert!(!rec.live_view().active);
}

#[test]
fn nothing_is_captured_while_the_transport_is_stopped() {
    let d = Dir::new("stopped");
    let rec = Recorder::new();
    rec.start(&[input(1, 0, None, &d.0, "N")], 1, RATE, PCM24)
        .unwrap();
    run_audio(&rec, 1, 20, 128, |_| -1, 0);
    stop_and_finish(&rec);
    assert!(rec.take_finished_passes().is_empty());
    assert!(!d.p("N Take 1.wav").exists());
}

// CP08bi: the free-disk-space check (JUCE `Recorder::start`: refuse below 64 MiB, per folder, when the system can tell).

fn ten_mb_free(_: &Path) -> Option<u64> {
    Some(10 * 1024 * 1024)
}
fn gigabytes_free(_: &Path) -> Option<u64> {
    Some(8 * 1024 * 1024 * 1024)
}
fn cannot_tell(_: &Path) -> Option<u64> {
    None
}

#[test]
fn start_is_refused_when_the_folder_has_too_little_free_space() {
    let d = Dir::new("lowdisk");
    let rec = Recorder::new();
    rec.set_free_space_source(ten_mb_free);
    let err = rec
        .start(&[input(1, 0, None, &d.0, "Vox")], 1, RATE, PCM24)
        .unwrap_err();
    assert_eq!(
        err,
        "There is not enough free disk space to record (10 MB free)."
    );
    assert!(!rec.is_busy(), "nothing was started");
}

#[test]
fn start_works_with_enough_free_space_with_an_unknown_answer_and_without_a_source() {
    let d = Dir::new("okdisk");
    for source in [Some(gigabytes_free as FreeSpaceFn), Some(cannot_tell), None] {
        let rec = Recorder::new();
        if let Some(f) = source {
            rec.set_free_space_source(f);
        }
        rec.start(&[input(1, 0, None, &d.0, "Vox")], 1, RATE, PCM24)
            .unwrap();
        rec.capture(&[], 0, 0, 0, false);
        stop_and_finish(&rec);
        let _ = rec.take_finished_passes();
    }
}

#[test]
fn the_minimum_can_be_changed() {
    let d = Dir::new("mindisk");
    let rec = Recorder::new();
    rec.set_free_space_source(ten_mb_free);
    rec.set_min_free_bytes(1024 * 1024);
    rec.start(&[input(1, 0, None, &d.0, "Vox")], 1, RATE, PCM24)
        .unwrap();
    rec.capture(&[], 0, 0, 0, false);
    stop_and_finish(&rec);
}

/// The real system call, through the real wiring: no disk has this much free space.
#[cfg(target_os = "linux")]
#[test]
fn the_real_probe_refuses_an_impossible_minimum() {
    let d = Dir::new("realdisk");
    let rec = Recorder::new();
    rec.set_free_space_source(yamaar_audio_io::disk_space::available_bytes);
    rec.set_min_free_bytes(u64::MAX);
    let err = rec
        .start(&[input(1, 0, None, &d.0, "Vox")], 1, RATE, PCM24)
        .unwrap_err();
    assert!(
        err.starts_with("There is not enough free disk space to record ("),
        "{err}"
    );
}
