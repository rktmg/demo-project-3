//! `yamaar play`: a long audio file is streamed from disk (like the GUI), not decoded whole.
//! Uses ALSA's `null` device (needs no hardware); skipped where there is none.
use std::process::Command;
use yamaar_media::{wav, AudioBuffer, SampleFormat};
use yamaar_model::{Asset, Clip, Project, Track, TrackKind};

#[test]
fn a_long_file_is_streamed_by_the_play_command() {
    let dir = std::env::temp_dir().join(format!("yamaar-cli-play-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let frames = yamaar_engine::STREAM_THRESHOLD_FRAMES + 48_000;
    let mut b = AudioBuffer::new(48_000, 2, frames);
    for f in 0..frames {
        b.channels[0][f] = ((f % 100) as f32 / 400.0).min(0.2);
        b.channels[1][f] = b.channels[0][f];
    }
    let wav_path = dir.join("long.wav");
    std::fs::write(
        &wav_path,
        wav::write(&b, SampleFormat::Float32, None).unwrap(),
    )
    .unwrap();
    let mut p = Project::new("cli", "Cli");
    p.settings.bpm = 120.0;
    p.assets.push(Asset {
        id: "a".into(),
        storage: "external".into(),
        path: wav_path.to_string_lossy().to_string(),
        relative_path: "long.wav".into(),
        sample_rate: 48_000.0,
        duration_seconds: frames as f64 / 48_000.0,
        channels: 2,
        raw: Default::default(),
    });
    p.tracks.push(Track::new(1, "A", TrackKind::Audio));
    p.tracks.push(Track::new(2, "Master", TrackKind::Master));
    p.clips.push(Clip::new_audio(10, 1, "a", 0.0, 4.0));
    let proj = dir.join("p.yamaarproject");
    std::fs::write(&proj, yamaar_project::write_project_string(&p)).unwrap();

    let out = Command::new(env!("CARGO_BIN_EXE_yamaar"))
        .args(["play", proj.to_str().unwrap(), "--auto", "--device", "null"])
        .output()
        .unwrap();
    let text = String::from_utf8_lossy(&out.stdout).to_string();
    let err = String::from_utf8_lossy(&out.stderr).to_string();
    let _ = std::fs::remove_dir_all(&dir);
    if !out.status.success() && (err.contains("device") || err.contains("backend")) {
        eprintln!("no audio back-end: skipped ({err})");
        return;
    }
    assert!(out.status.success(), "{text}\n{err}");
    assert!(text.contains("1 audio asset(s) loaded"), "{text}");
    assert!(text.contains("1 clip(s) streamed from disk"), "{text}");
}
