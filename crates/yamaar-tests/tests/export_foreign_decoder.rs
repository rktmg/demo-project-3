//! I7 independent check: CAF and AU files written by the export are decoded by ffmpeg / ffprobe (a decoder we did not write),
//! and the samples must match the rendered audio. Skipped (with a message, NOT counted as verification) when ffmpeg is absent.
mod common;
use common::*;
use std::process::Command;
use yamaar_engine::export::*;
use yamaar_engine::MemorySources;
use yamaar_media::SampleFormat;

fn have(tool: &str) -> bool {
    Command::new(tool).arg("-version").output().is_ok()
}

#[test]
fn ffmpeg_decodes_our_caf_and_au_files_to_the_rendered_samples() {
    if !have("ffmpeg") || !have("ffprobe") {
        eprintln!(
            "SKIPPED: ffmpeg/ffprobe not installed; CAF/AU were NOT checked with a foreign decoder"
        );
        return;
    }
    let dir = std::env::temp_dir().join(format!("yamaar-foreign-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    // distinct, non-symmetric channels so a swapped or merged channel shows
    let n = 24000usize;
    let l: Vec<f32> = (0..n).map(|i| 0.5 * ((i as f32) * 0.05).sin()).collect();
    let r: Vec<f32> = (0..n).map(|i| 0.25 * ((i as f32) * 0.11).cos()).collect();
    let mut srcs = MemorySources::new();
    srcs.insert("a", stereo(l.clone(), r.clone()));
    let mut p = base_project();
    add_audio_track(&mut p, 1, "a", 1.0);
    for (fmt, ext) in [(FileFormat::Caf, "caf"), (FileFormat::Au, "au")] {
        for (sf, bits, codec_hint, tol) in [
            (SampleFormat::Pcm16, 16, "pcm_s16", 1.0 / 32768.0),
            (SampleFormat::Pcm24, 24, "pcm_s24", 1.0 / 8_388_608.0),
            (SampleFormat::Pcm32, 32, "pcm_s32", 1e-6),
            (SampleFormat::Float32, 32, "pcm_f32", 1e-7),
        ] {
            let path = dir.join(format!("t-{bits}-{codec_hint}.{ext}"));
            let mut s = ExportSettings::new(path.clone());
            s.format = fmt;
            s.sample_format = sf;
            s.normalise = false;
            s.include_tail = false;
            s.sample_rate = 48000;
            let o = run_export(&p, &srcs, &s, &ExportControl::new()).unwrap();
            let probe = Command::new("ffprobe")
                .args([
                    "-v",
                    "error",
                    "-show_entries",
                    "stream=codec_name,sample_rate,channels",
                    "-of",
                    "csv=p=0",
                ])
                .arg(&path)
                .output()
                .unwrap();
            let text = String::from_utf8_lossy(&probe.stdout).trim().to_string();
            assert!(
                probe.status.success(),
                "{ext} {codec_hint}: ffprobe failed: {}",
                String::from_utf8_lossy(&probe.stderr)
            );
            let parts: Vec<&str> = text.split(',').collect();
            assert_eq!(parts[1], "48000", "{ext} {codec_hint}: {text}");
            assert_eq!(parts[2], "2", "{ext} {codec_hint}: {text}");
            assert!(
                parts[0].starts_with("pcm_"),
                "{ext} {codec_hint}: codec {text}"
            );
            let pcm = Command::new("ffmpeg")
                .args(["-v", "error", "-i"])
                .arg(&path)
                .args(["-f", "f32le", "-acodec", "pcm_f32le", "-"])
                .output()
                .unwrap();
            assert!(
                pcm.status.success(),
                "{ext} {codec_hint}: ffmpeg: {}",
                String::from_utf8_lossy(&pcm.stderr)
            );
            let v: Vec<f32> = pcm
                .stdout
                .as_chunks()
                .0
                .iter()
                .map(|b| f32::from_le_bytes(*b))
                .collect();
            assert_eq!(
                v.len() / 2,
                (o.duration_seconds * 48000.0).round() as usize,
                "{ext} {codec_hint}: length"
            );
            assert!(
                v.len() / 2 >= n,
                "{ext} {codec_hint}: frames {}",
                v.len() / 2
            );
            let mut worst = 0.0f32;
            for i in 0..n {
                worst = worst
                    .max((v[2 * i] - l[i]).abs())
                    .max((v[2 * i + 1] - r[i]).abs());
            }
            assert!(
                worst <= tol as f32 * 1.01 + 1e-7,
                "{ext} {codec_hint}: foreign decode differs by {worst} (tolerance {tol})"
            );
        }
    }
    let _ = std::fs::remove_dir_all(&dir);
}
