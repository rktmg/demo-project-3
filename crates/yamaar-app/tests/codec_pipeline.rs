//! The codec work end to end through the application's own paths: a file the person imports (`assets::load_assets`, the same
//! extension dispatch the Browser, the Audio Editor and the engine use), the Browser's preview player (`Preview::start_on` on the
//! deterministic `ManualBackend`, pulled like a sound card would), and the export pipeline (WAV float, FLAC 24-bit, AIFF 24-bit
//! read back with our own readers). Every result is compared with ffmpeg's decode of the same source file (the `.pcmf`,
//! `.aacpcm`, `.fpcm` and `.pcm32` references stored next to the fixtures), after fitting the one gain the mixer applies.
use std::path::{Path, PathBuf};
use yamaar_audio_io::manual::ManualBackend;
use yamaar_engine::export::{run_export, ExportControl, ExportSettings, FileFormat};
use yamaar_media::{aiff, flac, wav, SampleFormat};
use yamaar_model::{Asset, Clip, Project, Track, TrackKind};

fn dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../yamaar-media/tests/fixtures/codec")
}

/// (file, reference file, reference format, first reference frame to compare from)
struct Case {
    file: &'static str,
    reference: &'static str,
    kind: Ref,
    skip: usize,
}

#[derive(Clone, Copy)]
enum Ref {
    F32,
    I32,
}

/// 48 kHz files of every importable family: no resampling happens between the decoder and the comparison.
const CASES: &[Case] = &[
    Case {
        file: "m48.mp3",
        reference: "m48.pcmf",
        kind: Ref::F32,
        skip: 0,
    },
    Case {
        file: "b48s.aac",
        reference: "b48s.aacpcm",
        kind: Ref::F32,
        skip: 0,
    },
    Case {
        file: "b48s.m4a",
        reference: "b48s.aacpcm",
        kind: Ref::F32,
        skip: 1024,
    },
    Case {
        file: "alac_s24.m4a",
        reference: "alac_s24.m4a.fpcm",
        kind: Ref::F32,
        skip: 0,
    },
    Case {
        file: "alac_s24.caf",
        reference: "alac_s24.caf.fpcm",
        kind: Ref::F32,
        skip: 0,
    },
    Case {
        file: "mono48.flac",
        reference: "mono48.pcm32",
        kind: Ref::I32,
        skip: 0,
    },
    Case {
        file: "mono48_24.flac",
        reference: "mono48_24.pcm32",
        kind: Ref::I32,
        skip: 0,
    },
    Case {
        file: "o48m_q3.ogg",
        reference: "o48m_q3.pcmf",
        kind: Ref::F32,
        skip: 0,
    },
];

/// The reference, per channel (`channels` interleaved in the file).
fn reference(c: &Case, channels: usize) -> Vec<Vec<f32>> {
    let b = std::fs::read(dir().join(c.reference)).unwrap();
    let v: Vec<f32> = b
        .as_chunks()
        .0
        .iter()
        .map(|a| match c.kind {
            Ref::F32 => f32::from_le_bytes(*a),
            Ref::I32 => (i32::from_le_bytes(*a) as f64 / 2147483648.0) as f32,
        })
        .collect();
    (0..channels)
        .map(|ch| {
            v.iter()
                .skip(ch)
                .step_by(channels)
                .skip(c.skip)
                .copied()
                .collect()
        })
        .collect()
}

fn project_for(path: &Path, rate: f64, seconds: f64, channels: usize) -> Project {
    let mut p = Project::new("codec", "Codec");
    p.settings.bpm = 120.0;
    p.tracks = vec![
        Track::new(1, "Audio", TrackKind::Audio),
        Track::new(2, "Master", TrackKind::Master),
    ];
    p.assets.push(Asset {
        id: "a".into(),
        storage: "absolute".into(),
        path: path.to_string_lossy().into_owned(),
        relative_path: String::new(),
        sample_rate: rate,
        duration_seconds: seconds,
        channels: channels as i64,
        raw: yamaar_core::Obj::new(),
    });
    p.clips.push(Clip::new_audio(1, 1, "a", 0.0, seconds * 2.0));
    p
}

/// Least-squares gain of `got` against `want` over `n` frames starting at `off` in `got`; returns (gain, worst error after it).
fn fit(got: &[f32], want: &[f32], off: usize, n: usize) -> (f64, f64) {
    let (mut gw, mut ww) = (0.0f64, 0.0f64);
    for i in 0..n {
        gw += f64::from(got[off + i]) * f64::from(want[i]);
        ww += f64::from(want[i]) * f64::from(want[i]);
    }
    let g = if ww > 0.0 { gw / ww } else { 0.0 };
    let worst = (0..n)
        .map(|i| (f64::from(got[off + i]) - g * f64::from(want[i])).abs())
        .fold(0.0, f64::max);
    (g, worst)
}

fn check_channels(
    name: &str,
    got: &[Vec<f32>],
    want: &[Vec<f32>],
    off: usize,
    tol: f64,
    skip: usize,
    tail: usize,
) {
    let want: Vec<&[f32]> = want
        .iter()
        .map(|w| &w[skip.min(w.len())..w.len().saturating_sub(tail).max(skip.min(w.len()))])
        .collect();
    let off = off + skip;
    let n = want[0]
        .len()
        .min(got[0].len().saturating_sub(off))
        .min(40000);
    assert!(n > 1500, "{name}: only {n} frames to compare");
    for c in 0..want.len() {
        let gc = &got[c.min(got.len() - 1)];
        let (g, worst) = fit(gc, want[c], off, n);
        assert!((0.3..1.6).contains(&g), "{name} ch {c}: mixer gain {g}");
        assert!(
            worst < tol,
            "{name} ch {c}: worst error {worst:e} (gain {g})"
        );
    }
}

#[test]
fn import_then_export_every_family_matches_ffmpeg() {
    let tmp = std::env::temp_dir().join(format!("yamaar-codec-pipe-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&tmp);
    std::fs::create_dir_all(&tmp).unwrap();
    for c in CASES {
        let path = dir().join(c.file);
        let dec =
            yamaar_app::assets::read_audio(&path).unwrap_or_else(|e| panic!("{}: {e}", c.file));
        assert_eq!(dec.sample_rate, 48000, "{}", c.file);
        let ch = dec.channels.len();
        let want = reference(c, ch);
        let secs = dec.frames() as f64 / 48000.0;
        let p = project_for(&path, 48000.0, secs, ch);
        // import through the project's asset loader
        let (srcs, rep) = yamaar_app::assets::load_assets(&p, Path::new(""), None);
        assert!(
            rep.problems.is_empty() && rep.loaded == 1,
            "{}: {:?}",
            c.file,
            rep.problems
        );
        for (fmt, sf, ext, tol) in [
            (FileFormat::Wav, SampleFormat::Float32, "wav", 2e-6),
            (FileFormat::Flac, SampleFormat::Pcm24, "flac", 2e-6),
            (FileFormat::Aiff, SampleFormat::Pcm24, "aif", 2e-6),
        ] {
            let mut s = ExportSettings::new(tmp.join(format!("{}.{ext}", c.file)));
            s.format = fmt;
            s.sample_format = sf;
            s.normalise = false;
            s.include_tail = false;
            let o = run_export(&p, &srcs, &s, &ExportControl::new())
                .unwrap_or_else(|e| panic!("{} {ext}: {e}", c.file));
            assert!(!o.cancelled);
            let bytes = std::fs::read(&s.path).unwrap();
            let back = match ext {
                "wav" => wav::read(&bytes),
                "flac" => flac::read(&bytes),
                _ => aiff::read(&bytes),
            }
            .unwrap();
            assert_eq!(back.sample_rate, 48000);
            check_channels(
                &format!("{} -> {ext}", c.file),
                &back.channels,
                &want,
                0,
                tol,
                0,
                0,
            );
        }
    }
    let _ = std::fs::remove_dir_all(&tmp);
}

#[test]
fn the_browser_preview_plays_every_family_like_ffmpeg_decodes_it() {
    for c in CASES {
        let path = dir().join(c.file);
        let dec = yamaar_app::assets::read_audio(&path).unwrap();
        let want = reference(c, dec.channels.len());
        let backend = ManualBackend::default();
        let mut pv = yamaar_app::preview::Preview::start_on(
            &backend,
            None,
            48000,
            512,
            path.to_str().unwrap(),
            0.8,
        )
        .unwrap_or_else(|e| panic!("{}: {e}", c.file));
        let cb = backend
            .last
            .lock()
            .unwrap()
            .clone()
            .expect("the preview opened a stream");
        // pull like a sound card: the render thread fills the ring, so wait for the first sound
        let mut out: Vec<f32> = Vec::new();
        let target = 48000 * 2 * 2; // 2 s of stereo frames are plenty to compare
        let t0 = std::time::Instant::now();
        let mut buf = vec![0f32; 512 * 2];
        let mut started = false;
        while out.len() < target && t0.elapsed().as_secs() < 30 {
            cb.lock().unwrap().process(&mut buf, 2);
            if !started && buf.iter().all(|v| *v == 0.0) {
                std::thread::sleep(std::time::Duration::from_millis(5));
                continue; // nothing rendered yet: the stream is still priming
            }
            started = true;
            out.extend_from_slice(&buf);
            // about 3x real time: slow enough that the render thread never underruns the ring
            std::thread::sleep(std::time::Duration::from_millis(3));
        }
        let _ = pv.poll();
        let got: Vec<Vec<f32>> = (0..2)
            .map(|ch| out.iter().skip(ch).step_by(2).copied().collect())
            .collect();
        // the player fades in over its first ~1000 frames (a declick ramp), so line up on the frames after it; the live path
        // may also start a little late
        const RAMP: usize = 2048;
        let probe = 1500usize.min(want[0].len().saturating_sub(RAMP));
        let mut best = (usize::MAX, f64::MAX);
        for off in 0..40000usize {
            if off + RAMP + probe > got[0].len() {
                break;
            }
            let (g, w) = fit(&got[0], &want[0][RAMP..], off + RAMP, probe);
            if (0.3..1.6).contains(&g) && w < best.1 {
                best = (off, w);
            }
        }
        assert!(
            best.1 < 1e-4,
            "{}: the preview never lined up with the decode (best {:?})",
            c.file,
            best
        );
        check_channels(
            &format!("preview {}", c.file),
            &got,
            &want[..1.min(want.len())],
            best.0,
            5e-6,
            RAMP,
            RAMP,
        );
    }
}
