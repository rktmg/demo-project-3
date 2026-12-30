//! CP08aw: export to a file (port of the JUCE ExportTests cases that apply to the Rust export pipeline).
mod common;
use common::*;
use std::path::PathBuf;
use yamaar_engine::export::*;
use yamaar_engine::{render_project, MemorySources, RenderSettings, SourceProvider};
use yamaar_media::{aiff, au, caf, wav, SampleFormat};
use yamaar_model::{EffectKind, Project};

/// 1 s of a 0.5-amplitude 440 Hz sine on one track (120 bpm: 2 beats).
fn sine_project(amp: f32) -> (Project, MemorySources) {
    let mut srcs = MemorySources::new();
    let s = sine(440.0, amp, 48000, FS);
    srcs.insert("a", stereo(s.clone(), s));
    let mut p = base_project();
    add_audio_track(&mut p, 1, "a", 2.0);
    (p, srcs)
}

struct Dir(PathBuf);
impl Dir {
    fn new(tag: &str) -> Dir {
        let d = std::env::temp_dir().join(format!("yamaar-export-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        Dir(d)
    }
    fn file(&self, n: &str) -> PathBuf {
        self.0.join(n)
    }
    fn names(&self) -> Vec<String> {
        let mut v: Vec<String> = std::fs::read_dir(&self.0)
            .unwrap()
            .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
            .collect();
        v.sort();
        v
    }
}
impl Drop for Dir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn settings(path: PathBuf) -> ExportSettings {
    let mut s = ExportSettings::new(path);
    s.normalise = false;
    s.include_tail = false;
    s
}

fn run(p: &Project, srcs: &MemorySources, s: &ExportSettings) -> Result<ExportOutcome, String> {
    run_export(p, srcs, s, &ExportControl::new())
}

#[test]
fn wav_file_has_the_chosen_format_for_every_depth_and_channel_count() {
    let d = Dir::new("fmt");
    let (p, srcs) = sine_project(0.5);
    for (sf, bits, float) in [
        (SampleFormat::Pcm16, 16, false),
        (SampleFormat::Pcm24, 24, false),
        (SampleFormat::Pcm32, 32, false),
        (SampleFormat::Float32, 32, true),
    ] {
        for mono in [false, true] {
            let mut s = settings(d.file("a.wav"));
            s.sample_format = sf;
            s.mono = mono;
            s.overwrite = true;
            let o = run(&p, &srcs, &s).unwrap();
            assert_eq!((o.bits, o.floating_point), (bits, float));
            assert_eq!(o.channels, if mono { 1 } else { 2 });
            let back = wav::read(&std::fs::read(d.file("a.wav")).unwrap()).unwrap();
            assert_eq!(back.channels.len(), o.channels);
            assert_eq!(back.frames(), 48000);
            assert_eq!(
                o.file_bytes,
                std::fs::metadata(d.file("a.wav")).unwrap().len()
            );
        }
    }
}

#[test]
fn aiff_file_is_written_and_float_aiff_keeps_every_sample() {
    let d = Dir::new("aiff");
    let (p, srcs) = sine_project(0.5);
    let mut s = settings(d.file("a.aiff"));
    s.format = FileFormat::Aiff;
    s.sample_format = SampleFormat::Pcm24;
    run(&p, &srcs, &s).unwrap();
    let back = aiff::read(&std::fs::read(d.file("a.aiff")).unwrap()).unwrap();
    assert_eq!((back.channels.len(), back.frames()), (2, 48000));
    // AIFF-C float: equal to the offline render bit for bit
    s.sample_format = SampleFormat::Float32;
    s.path = d.file("b.aiff");
    run(&p, &srcs, &s).unwrap();
    let f = aiff::read(&std::fs::read(d.file("b.aiff")).unwrap()).unwrap();
    let r = render_project(
        &p,
        &srcs,
        &RenderSettings {
            sample_rate: FS,
            ..Default::default()
        },
    );
    assert_eq!(f.channels, r.audio.channels);
    // a decoder we did not write reads it the same (when ffmpeg is installed)
    if let Ok(o) = std::process::Command::new("ffmpeg")
        .args(["-v", "error", "-i"])
        .arg(d.file("b.aiff"))
        .args(["-f", "f32le", "-ac", "2", "-"])
        .output()
    {
        if o.status.success() && !o.stdout.is_empty() {
            let got: Vec<f32> = o
                .stdout
                .as_chunks()
                .0
                .iter()
                .map(|c| f32::from_le_bytes(*c))
                .collect();
            assert_eq!(got.len(), 2 * f.frames());
            for i in (0..f.frames()).step_by(97) {
                assert_eq!(got[2 * i], f.channels[0][i]);
                assert_eq!(got[2 * i + 1], f.channels[1][i]);
            }
        }
    }
}

#[test]
fn export_equals_the_offline_render_bit_for_bit_in_float() {
    let d = Dir::new("bits");
    let (p, srcs) = sine_project(0.5);
    let mut s = settings(d.file("a.wav"));
    s.sample_format = SampleFormat::Float32;
    run(&p, &srcs, &s).unwrap();
    let back = wav::read(&std::fs::read(d.file("a.wav")).unwrap()).unwrap();
    let r = render_project(
        &p,
        &srcs,
        &RenderSettings {
            sample_rate: FS,
            ..Default::default()
        },
    );
    assert_eq!(back.channels, r.audio.channels);
}

#[test]
fn mono_is_the_average_of_left_and_right() {
    let d = Dir::new("mono");
    let mut srcs = MemorySources::new();
    srcs.insert("a", stereo(vec![0.5; 48000], vec![0.1; 48000]));
    let mut p = base_project();
    add_audio_track(&mut p, 1, "a", 2.0);
    let mut s = settings(d.file("m.wav"));
    s.sample_format = SampleFormat::Float32;
    s.mono = true;
    run(&p, &srcs, &s).unwrap();
    let back = wav::read(&std::fs::read(d.file("m.wav")).unwrap()).unwrap();
    // the stereo mix pans a centred track equally, so compare with the rendered stereo average
    let r = render_project(
        &p,
        &srcs,
        &RenderSettings {
            sample_rate: FS,
            ..Default::default()
        },
    );
    for i in [0usize, 1000, 47999] {
        let avg = 0.5 * (r.audio.channels[0][i] + r.audio.channels[1][i]);
        assert!((back.channels[0][i] - avg).abs() < 1e-6);
    }
}

#[test]
fn range_start_and_end_choose_exact_slices() {
    let d = Dir::new("range");
    let (p, srcs) = sine_project(0.5);
    let mut s = settings(d.file("r.wav"));
    s.sample_format = SampleFormat::Float32;
    s.start_beat = 0.5;
    s.end_beat = Some(1.5);
    let o = run(&p, &srcs, &s).unwrap();
    assert_eq!(o.frames, 24000);
    let back = wav::read(&std::fs::read(d.file("r.wav")).unwrap()).unwrap();
    let full = render_project(
        &p,
        &srcs,
        &RenderSettings {
            sample_rate: FS,
            ..Default::default()
        },
    );
    assert_eq!(back.channels[0][..], full.audio.channels[0][12000..36000]);
}

#[test]
fn empty_or_reversed_range_creates_no_file() {
    let d = Dir::new("empty");
    let (p, srcs) = sine_project(0.5);
    for (a, b) in [(1.0, Some(1.0)), (2.0, Some(1.0)), (5.0, None)] {
        let mut s = settings(d.file("x.wav"));
        s.start_beat = a;
        s.end_beat = b;
        assert_eq!(
            run(&p, &srcs, &s).unwrap_err(),
            "The time range is empty: the end must be after the start."
        );
    }
    assert!(d.names().is_empty());
}

#[test]
fn bad_sample_rate_is_refused() {
    let d = Dir::new("rate");
    let (p, srcs) = sine_project(0.5);
    let mut s = settings(d.file("x.wav"));
    s.sample_rate = 100;
    assert_eq!(
        run(&p, &srcs, &s).unwrap_err(),
        "The sample rate is not valid."
    );
    assert!(d.names().is_empty());
}

#[test]
fn normalise_scales_the_peak_to_the_target_and_prevents_clipping() {
    let d = Dir::new("norm");
    let (p, srcs) = sine_project(1.9); // would clip without normalise
    let mut s = settings(d.file("n.wav"));
    s.sample_format = SampleFormat::Float32;
    s.normalise = true;
    s.overwrite = true;
    let o = run(&p, &srcs, &s).unwrap();
    assert!(o.normalised);
    assert!(
        (o.peak as f64 - 10f64.powf(-0.1 / 20.0)).abs() < 1e-4,
        "{}",
        o.peak
    );
    assert_eq!(o.over_samples, 0);
    assert!(o.warnings.is_empty(), "{:?}", o.warnings);
    s.normalise = false;
    s.sample_format = SampleFormat::Pcm16;
    let o = run(&p, &srcs, &s).unwrap();
    assert!(o.over_samples > 0);
    assert!(o.warnings.iter().any(|w| w.contains("were clipped")));
}

#[test]
fn normalise_of_silence_is_skipped_and_the_file_is_reported_silent() {
    let d = Dir::new("silent");
    let mut srcs = MemorySources::new();
    srcs.insert("a", stereo(vec![0.0; 48000], vec![0.0; 48000]));
    let mut p = base_project();
    add_audio_track(&mut p, 1, "a", 2.0);
    let mut s = settings(d.file("s.wav"));
    s.normalise = true;
    let o = run(&p, &srcs, &s).unwrap();
    assert!(o.silent && !o.normalised);
    assert!(o
        .warnings
        .iter()
        .any(|w| w.starts_with("Normalise was skipped")));
    assert!(o
        .warnings
        .iter()
        .any(|w| w.starts_with("The file is silent")));
}

#[test]
fn export_is_deterministic() {
    let d = Dir::new("det");
    let (p, srcs) = sine_project(0.9);
    let mut s = settings(d.file("d.wav"));
    s.normalise = true;
    s.sample_format = SampleFormat::Pcm16;
    s.dither = true;
    s.overwrite = true;
    run(&p, &srcs, &s).unwrap();
    let a = std::fs::read(d.file("d.wav")).unwrap();
    run(&p, &srcs, &s).unwrap();
    assert_eq!(a, std::fs::read(d.file("d.wav")).unwrap());
}

#[test]
fn dither_changes_16_bit_files_only() {
    let d = Dir::new("dither");
    let (p, srcs) = sine_project(0.3);
    let mut s = settings(d.file("d.wav"));
    s.overwrite = true;
    s.sample_format = SampleFormat::Pcm16;
    run(&p, &srcs, &s).unwrap();
    let plain = std::fs::read(d.file("d.wav")).unwrap();
    s.dither = true;
    let o = run(&p, &srcs, &s).unwrap();
    assert!(o.dither_applied);
    assert_ne!(plain, std::fs::read(d.file("d.wav")).unwrap());
    s.sample_format = SampleFormat::Pcm24;
    let o = run(&p, &srcs, &s).unwrap();
    assert!(!o.dither_applied);
    assert!(o
        .warnings
        .contains(&"Dither was not applied: it is only used for 16-bit files.".to_string()));
}

#[test]
fn effect_tail_is_included_trimmed_and_faded() {
    let d = Dir::new("tail");
    let (mut p, srcs) = sine_project(0.5);
    p.tracks[1]
        .effects
        .push(effect(1, EffectKind::Reverb, "reverb"));
    let mut s = settings(d.file("t.wav"));
    s.sample_format = SampleFormat::Float32;
    s.include_tail = true;
    s.max_tail_seconds = 10.0;
    let with = run(&p, &srcs, &s).unwrap();
    assert!(with.tail_seconds > 0.2, "{}", with.tail_seconds);
    assert!(with.tail_seconds <= 10.0);
    assert_eq!(with.frames as f64, (1.0 + with.tail_seconds) * 48000.0);
    let back = wav::read(&std::fs::read(d.file("t.wav")).unwrap()).unwrap();
    assert_eq!(back.frames() as u64, with.frames);
    assert!(back.channels[0].last().unwrap().abs() < 1e-3);
    s.include_tail = false;
    s.overwrite = true;
    let without = run(&p, &srcs, &s).unwrap();
    assert_eq!(without.frames, 48000);
    assert_eq!(without.tail_seconds, 0.0);
    // a shorter maximum cuts the tail
    s.include_tail = true;
    s.max_tail_seconds = 0.5;
    let short = run(&p, &srcs, &s).unwrap();
    assert!(short.tail_seconds <= 0.5 + 1e-9);
}

#[test]
fn overwrite_needs_permission_and_replaces_only_on_success() {
    let d = Dir::new("over");
    let (p, srcs) = sine_project(0.5);
    std::fs::write(d.file("o.wav"), b"old").unwrap();
    let mut s = settings(d.file("o.wav"));
    assert!(run(&p, &srcs, &s)
        .unwrap_err()
        .starts_with("The file already exists:"));
    assert_eq!(std::fs::read(d.file("o.wav")).unwrap(), b"old");
    s.overwrite = true;
    run(&p, &srcs, &s).unwrap();
    assert_ne!(std::fs::read(d.file("o.wav")).unwrap(), b"old");
    assert_eq!(d.names(), vec!["o.wav"], "no temp file is left behind");
}

#[test]
fn invalid_destinations_create_nothing() {
    let d = Dir::new("dest");
    let (p, srcs) = sine_project(0.5);
    let missing = d.file("nope").join("x.wav");
    let e = run(&p, &srcs, &settings(missing)).unwrap_err();
    assert!(e.starts_with("The folder does not exist:"), "{e}");
    std::fs::create_dir(d.file("sub.wav")).unwrap();
    let e = run(&p, &srcs, &settings(d.file("sub.wav"))).unwrap_err();
    assert!(
        e.starts_with("A folder with this name already exists:"),
        "{e}"
    );
    std::fs::write(d.file("f"), b"x").unwrap();
    let e = run(&p, &srcs, &settings(d.file("f").join("x.wav"))).unwrap_err();
    assert!(e.starts_with("The destination is not a folder:"), "{e}");
    assert_eq!(
        check_export_destination(std::path::Path::new(""), false).unwrap_err(),
        "No file name was given."
    );
    assert_eq!(d.names(), vec!["f", "sub.wav"]);
}

#[test]
fn cancel_writes_nothing_and_keeps_an_existing_file() {
    let d = Dir::new("cancel");
    let (p, srcs) = sine_project(0.5);
    std::fs::write(d.file("c.wav"), b"old").unwrap();
    let mut s = settings(d.file("c.wav"));
    s.overwrite = true;
    let control = ExportControl::new();
    control.request_cancel();
    let o = run_export(&p, &srcs, &s, &control).unwrap();
    assert!(o.cancelled);
    assert_eq!(std::fs::read(d.file("c.wav")).unwrap(), b"old");
    assert_eq!(d.names(), vec!["c.wav"]);
}

#[test]
fn progress_ends_at_one_and_never_goes_back() {
    let d = Dir::new("prog");
    let (p, srcs) = sine_project(0.5);
    let control = std::sync::Arc::new(ExportControl::new());
    let watcher = {
        let c = control.clone();
        std::thread::spawn(move || {
            let mut last = 0.0f32;
            let mut ok = true;
            for _ in 0..2000 {
                let now = c.progress();
                ok &= now >= last;
                last = now;
                if now >= 1.0 {
                    break;
                }
                std::thread::yield_now();
            }
            ok
        })
    };
    run_export(&p, &srcs, &settings(d.file("p.wav")), &control).unwrap();
    assert!(watcher.join().unwrap());
    assert_eq!(control.progress(), 1.0);
}

/// Decodes `path` with the independent ffmpeg to 16-bit stereo PCM; `None` when ffmpeg is not installed (NOT VERIFIED).
fn ffmpeg_pcm(path: &std::path::Path) -> Option<Vec<i16>> {
    let out = std::process::Command::new("ffmpeg")
        .args(["-v", "error", "-i"])
        .arg(path)
        .args(["-f", "s16le", "-ac", "2", "-"])
        .output()
        .ok()?;
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    Some(
        out.stdout
            .chunks(2)
            .map(|c| i16::from_le_bytes([c[0], c[1]]))
            .collect(),
    )
}

#[test]
fn flac_export_holds_exactly_the_rendered_audio() {
    let d = Dir::new("flac");
    let (p, srcs) = sine_project(0.5);
    for (sf, tag) in [(SampleFormat::Pcm16, "16"), (SampleFormat::Pcm24, "24")] {
        let mut s = settings(d.file(&format!("a{tag}.flac")));
        s.format = FileFormat::Flac;
        s.sample_format = sf;
        let o = run(&p, &srcs, &s).unwrap();
        assert!(!o.cancelled && o.frames == 48000, "{o:?}");
        let bytes = std::fs::read(&s.path).unwrap();
        assert_eq!(&bytes[..4], b"fLaC");
        assert_eq!(o.file_bytes as usize, bytes.len());
        // the same project exported as WAV has the same samples: compare through ffmpeg when it is there
        let mut w = settings(d.file(&format!("a{tag}.wav")));
        w.sample_format = sf;
        run(&p, &srcs, &w).unwrap();
        if sf == SampleFormat::Pcm16 {
            match (ffmpeg_pcm(&s.path), ffmpeg_pcm(&w.path)) {
                (Some(a), Some(b)) => assert_eq!(a, b, "FLAC and WAV decode to the same samples"),
                _ => eprintln!("NOT VERIFIED: ffmpeg is not installed"),
            }
        }
    }
    // FLAC refuses a depth it cannot hold, and the file is not left behind
    let mut bad = settings(d.file("bad.flac"));
    bad.format = FileFormat::Flac;
    bad.sample_format = SampleFormat::Float32;
    assert!(run(&p, &srcs, &bad).is_err());
    assert!(!d.file("bad.flac").exists());
}

#[test]
fn lossy_export_writes_a_real_file_or_says_what_is_missing() {
    let d = Dir::new("lossy");
    let (p, srcs) = sine_project(0.5);
    for (fmt, name) in [(FileFormat::Mp3, "a.mp3"), (FileFormat::Ogg, "a.ogg")] {
        let mut s = settings(d.file(name));
        s.format = fmt;
        s.lossy_kbps = 192;
        match run(&p, &srcs, &s) {
            Ok(o) => {
                assert!(!o.cancelled && o.file_bytes > 1000, "{o:?}");
                let pcm =
                    ffmpeg_pcm(&s.path).expect("the export needed ffmpeg, so it is installed");
                let peak = pcm.iter().map(|v| v.unsigned_abs()).max().unwrap();
                assert!((12_000..20_000).contains(&peak), "{fmt:?} peak {peak}");
            }
            Err(e) => {
                // without ffmpeg the failure names it and no file is left
                assert!(e.contains("ffmpeg"), "{e}");
                assert!(!s.path.exists());
            }
        }
    }
    // MP3 above 48 kHz is refused with the reason
    let mut hi = settings(d.file("hi.mp3"));
    hi.format = FileFormat::Mp3;
    hi.sample_rate = 96000;
    if let Err(e) = run(&p, &srcs, &hi) {
        assert!(e.contains("48 kHz") || e.contains("ffmpeg"), "{e}");
    } else {
        panic!("96 kHz MP3 must be refused");
    }
}

// ─── I7: CAF and AU export ────────────────────────────────────────────────────

/// CAF export produces a valid CAF file that round-trips cleanly.
#[test]
fn caf_export_round_trips_pcm16() {
    let d = Dir::new("caf16");
    let (p, srcs) = sine_project(0.5);
    let mut s = settings(d.file("out.caf"));
    s.format = FileFormat::Caf;
    s.sample_format = SampleFormat::Pcm16;
    let o = run(&p, &srcs, &s).unwrap();
    assert!(!o.cancelled);
    assert_eq!(o.channels, 2);
    assert_eq!(o.frames, 48000);
    let bytes = std::fs::read(d.file("out.caf")).unwrap();
    let back = caf::read(&bytes).unwrap();
    assert_eq!(back.sample_rate, 48000);
    assert_eq!(back.channels.len(), 2);
    assert_eq!(back.frames(), 48000);
    // 16-bit PCM: round-trip error ≤ 1 LSB (~3e-5)
    for (a, b) in srcs.audio("a").unwrap().channels[0]
        .iter()
        .zip(&back.channels[0])
    {
        assert!((a - b).abs() < 4e-5, "sample mismatch: {a} vs {b}");
    }
}

/// CAF export with 24-bit PCM.
#[test]
fn caf_export_pcm24() {
    let d = Dir::new("caf24");
    let (p, srcs) = sine_project(0.5);
    let mut s = settings(d.file("out.caf"));
    s.format = FileFormat::Caf;
    s.sample_format = SampleFormat::Pcm24;
    let o = run(&p, &srcs, &s).unwrap();
    assert_eq!(o.bits, 24);
    let bytes = std::fs::read(d.file("out.caf")).unwrap();
    let back = caf::read(&bytes).unwrap();
    assert_eq!(back.frames(), 48000);
}

/// CAF export with Float32.
#[test]
fn caf_export_float32() {
    let d = Dir::new("caf_f32");
    let (p, srcs) = sine_project(0.5);
    let mut s = settings(d.file("out.caf"));
    s.format = FileFormat::Caf;
    s.sample_format = SampleFormat::Float32;
    let o = run(&p, &srcs, &s).unwrap();
    assert_eq!(o.bits, 32);
    assert!(o.floating_point);
    let bytes = std::fs::read(d.file("out.caf")).unwrap();
    let back = caf::read(&bytes).unwrap();
    assert_eq!(back.frames(), 48000);
    // Float32: lossless
    let src = &srcs.audio("a").unwrap().channels[0];
    for (a, b) in src.iter().zip(&back.channels[0]) {
        assert!((a - b).abs() < 1e-7, "float mismatch: {a} vs {b}");
    }
}

/// CAF mono export.
#[test]
fn caf_export_mono() {
    let d = Dir::new("caf_mono");
    let (p, srcs) = sine_project(0.5);
    let mut s = settings(d.file("out.caf"));
    s.format = FileFormat::Caf;
    s.sample_format = SampleFormat::Pcm24;
    s.mono = true;
    let o = run(&p, &srcs, &s).unwrap();
    assert_eq!(o.channels, 1);
    let bytes = std::fs::read(d.file("out.caf")).unwrap();
    let back = caf::read(&bytes).unwrap();
    assert_eq!(back.channels.len(), 1);
    assert_eq!(back.frames(), 48000);
}

/// AU export produces a valid .au file that round-trips cleanly.
#[test]
fn au_export_round_trips_pcm16() {
    let d = Dir::new("au16");
    let (p, srcs) = sine_project(0.5);
    let mut s = settings(d.file("out.au"));
    s.format = FileFormat::Au;
    s.sample_format = SampleFormat::Pcm16;
    let o = run(&p, &srcs, &s).unwrap();
    assert!(!o.cancelled);
    assert_eq!(o.channels, 2);
    assert_eq!(o.frames, 48000);
    let bytes = std::fs::read(d.file("out.au")).unwrap();
    let back = au::read(&bytes).unwrap();
    assert_eq!(back.sample_rate, 48000);
    assert_eq!(back.channels.len(), 2);
    assert_eq!(back.frames(), 48000);
    // 16-bit PCM: round-trip error ≤ 1 LSB (~3e-5)
    for (a, b) in srcs.audio("a").unwrap().channels[0]
        .iter()
        .zip(&back.channels[0])
    {
        assert!((a - b).abs() < 4e-5, "sample mismatch: {a} vs {b}");
    }
}

/// AU export with 24-bit PCM.
#[test]
fn au_export_pcm24() {
    let d = Dir::new("au24");
    let (p, srcs) = sine_project(0.5);
    let mut s = settings(d.file("out.au"));
    s.format = FileFormat::Au;
    s.sample_format = SampleFormat::Pcm24;
    let o = run(&p, &srcs, &s).unwrap();
    assert_eq!(o.bits, 24);
    let bytes = std::fs::read(d.file("out.au")).unwrap();
    let back = au::read(&bytes).unwrap();
    assert_eq!(back.frames(), 48000);
}

/// AU export with Float32.
#[test]
fn au_export_float32() {
    let d = Dir::new("au_f32");
    let (p, srcs) = sine_project(0.5);
    let mut s = settings(d.file("out.au"));
    s.format = FileFormat::Au;
    s.sample_format = SampleFormat::Float32;
    let o = run(&p, &srcs, &s).unwrap();
    assert!(o.floating_point);
    let bytes = std::fs::read(d.file("out.au")).unwrap();
    let back = au::read(&bytes).unwrap();
    assert_eq!(back.frames(), 48000);
    // Float32: lossless
    let src = &srcs.audio("a").unwrap().channels[0];
    for (a, b) in src.iter().zip(&back.channels[0]) {
        assert!((a - b).abs() < 1e-7, "float mismatch: {a} vs {b}");
    }
}

/// AU mono export.
#[test]
fn au_export_mono() {
    let d = Dir::new("au_mono");
    let (p, srcs) = sine_project(0.5);
    let mut s = settings(d.file("out.au"));
    s.format = FileFormat::Au;
    s.sample_format = SampleFormat::Pcm24;
    s.mono = true;
    let o = run(&p, &srcs, &s).unwrap();
    assert_eq!(o.channels, 1);
    let bytes = std::fs::read(d.file("out.au")).unwrap();
    let back = au::read(&bytes).unwrap();
    assert_eq!(back.channels.len(), 1);
    assert_eq!(back.frames(), 48000);
}

/// FileFormat::ALL contains both CAF and AU.
#[test]
fn file_format_all_includes_caf_and_au() {
    assert!(FileFormat::ALL.contains(&FileFormat::Caf));
    assert!(FileFormat::ALL.contains(&FileFormat::Au));
    assert_eq!(FileFormat::Caf.extension(), "caf");
    assert_eq!(FileFormat::Au.extension(), "au");
    assert_eq!(FileFormat::Caf.name(), "CAF");
    assert_eq!(FileFormat::Au.name(), "AU");
    assert!(!FileFormat::Caf.is_lossy());
    assert!(!FileFormat::Au.is_lossy());
}
