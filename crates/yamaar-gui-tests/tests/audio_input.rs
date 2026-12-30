//! Audio input selection and capture wiring through the real shell (checkpoint 08ay).
//!
//! AUTOMATED tests only. The back-end is `ManualBackend` plus a scripted capture source (TEST DOUBLES): they prove the
//! wiring (Audio Input Device box -> choice -> saved -> capture stream -> recorder -> WAV file) and say NOTHING about real
//! sound cards or microphones. The real OS capture call path is tested in yamaar-tests (ALSA `null` device).

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};
use yamaar_app::device_host::DeviceHost;
use yamaar_app::gui::studio_shell::StudioShell;
use yamaar_audio_io::manual::ManualBackend;
use yamaar_engine::recorder::{RecordInput, Recorder};
use yamaar_media::SampleFormat;
use yamaar_midi_io::scripted::Scripted;
use yamaar_ui::settings::SettingsRequest as R;

mod support;
use support::mic::Mic;

fn tmp(name: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("yamaar-input-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    d
}

fn shell(dir: &Path) -> StudioShell {
    let mut sh = StudioShell::headless(1480, 900).expect("a system font");
    sh.install_devices(DeviceHost::with_backends(
        Box::new(Mic(ManualBackend::default(), 1)),
        Box::new(Scripted::new()),
        Some(dir.to_path_buf()),
    ));
    sh
}

fn request(sh: &mut StudioShell, r: R) {
    sh.app.studio.settings.requests.push(r);
    sh.pump_settings();
}

#[test]
fn the_input_box_lists_the_systems_inputs_and_starts_at_no_input() {
    let dir = tmp("list");
    let sh = shell(&dir);
    let a = &sh.app.studio.settings.audio;
    assert_eq!(a.inputs_found, ["Microphone", "Line In"]);
    assert_eq!(a.input, None);
    assert_eq!(a.input_name(), "No Input");
    assert!(a.inputs_text().contains("Microphone, Line In"));
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn choosing_an_input_shows_it_and_saves_it_without_reopening_the_output() {
    let dir = tmp("choose");
    let mut sh = shell(&dir);
    let before = sh.devices().unwrap().running().cloned();
    request(&mut sh, R::SetInput(Some(1)));
    let a = &sh.app.studio.settings.audio;
    assert_eq!((a.input, a.input_name().as_str()), (Some(1), "Line In"));
    assert_eq!(
        sh.devices().unwrap().audio.wanted.input.as_deref(),
        Some("line")
    );
    assert_eq!(sh.devices().unwrap().running().cloned(), before);
    // saved: a new host over the same folder starts with it
    let saved = std::fs::read_to_string(dir.join("audio-device.json")).unwrap();
    assert!(saved.contains("\"input\""), "{saved}");
    let sh2 = shell(&dir);
    assert_eq!(sh2.app.studio.settings.audio.input_name(), "Line In");
    // back to None
    let mut sh = sh2;
    request(&mut sh, R::SetInput(None));
    assert_eq!(sh.app.studio.settings.audio.input, None);
    assert_eq!(sh.devices().unwrap().audio.wanted.input, None);
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn a_number_outside_the_list_changes_nothing_and_says_so() {
    let dir = tmp("range");
    let mut sh = shell(&dir);
    request(&mut sh, R::SetInput(Some(0)));
    request(&mut sh, R::SetInput(Some(9)));
    assert_eq!(
        sh.devices().unwrap().audio.wanted.input.as_deref(),
        Some("mic")
    );
    assert!(sh.devices().unwrap().status.contains("no such audio input"));
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn a_saved_input_that_is_gone_is_not_opened_and_the_choice_is_kept() {
    let dir = tmp("gone");
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(
        dir.join("audio-device.json"),
        r#"{"version":1,"output":null,"input":"unplugged","sampleRate":0,"bufferSize":0}"#,
    )
    .unwrap();
    let sh = shell(&dir);
    let h = sh.devices().unwrap();
    let r = h.audio.resolve();
    assert_eq!(r.input, None);
    assert!(r.note.unwrap().contains("not connected"));
    assert_eq!(
        h.audio.wanted.input.as_deref(),
        Some("unplugged"),
        "the saved choice is not overwritten"
    );
    let a = &sh.app.studio.settings.audio;
    assert_eq!(a.input_name(), "unplugged  (not connected)");
    assert_eq!(a.inputs_ok, [true, true, false]);
    assert!(sh.devices().unwrap().running().is_some(), "playback runs");
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn nothing_is_opened_without_a_chosen_input() {
    let dir = tmp("none");
    let sh = shell(&dir);
    let rec = Arc::new(Recorder::new());
    let e = sh
        .devices()
        .unwrap()
        .open_capture(rec, Box::new(|_| (0, true)))
        .err()
        .unwrap();
    assert!(e.contains("No audio input is chosen"), "{e}");
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn a_device_that_refuses_to_open_is_reported() {
    let dir = tmp("refuse");
    let mut sh = shell(&dir);
    request(&mut sh, R::SetInput(Some(1)));
    let rec = Arc::new(Recorder::new());
    let e = sh
        .devices()
        .unwrap()
        .open_capture(rec, Box::new(|_| (0, true)))
        .err()
        .unwrap();
    assert!(e.contains("Line In refused to open"), "{e}");
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn audio_from_the_chosen_input_reaches_a_wav_file_through_the_recorder() {
    let dir = tmp("record");
    let mut sh = shell(&dir);
    request(&mut sh, R::SetInput(Some(0)));
    let rec = Arc::new(Recorder::new());
    let take_dir = dir.join("takes");
    rec.start(
        &[RecordInput {
            track_id: 1,
            left: 0,
            right: Some(1),
            folder: take_dir,
            base_name: "Mic".into(),
        }],
        2,
        48000.0,
        SampleFormat::Float32,
    )
    .unwrap();
    let mut pos = 0i64;
    let mut s = sh
        .devices()
        .unwrap()
        .open_capture(
            rec.clone(),
            Box::new(move |n| {
                let p = pos;
                pos += n as i64;
                (p, true)
            }),
        )
        .unwrap();
    s.start().unwrap();
    let end = Instant::now() + Duration::from_secs(10);
    while rec.live_view().frames < 4096 && Instant::now() < end {
        std::thread::sleep(Duration::from_millis(5));
    }
    s.stop().unwrap();
    drop(s);
    rec.request_stop();
    rec.capture(&[], 0, 0, 0, false);
    while rec.is_busy() && Instant::now() < end {
        std::thread::sleep(Duration::from_millis(2));
    }
    let passes = rec.take_finished_passes();
    assert_eq!(passes.len(), 1, "one continuous take");
    assert!(passes[0].frames >= 4096);
    assert_eq!(passes[0].dropped_frames, 0);
    let w = yamaar_media::wav::read(&std::fs::read(&passes[0].files[0].file).unwrap()).unwrap();
    // every frame of the device is in the file, in order, on the right channel
    for k in [0usize, 1, 511, 512, 4095] {
        assert!(
            (w.channels[0][k] - k as f32 / 100_000.0).abs() < 1e-9,
            "left {k}"
        );
        assert!(
            (w.channels[1][k] - (k as f32 + 0.5) / 100_000.0).abs() < 1e-9,
            "right {k}"
        );
    }
    let _ = std::fs::remove_dir_all(dir);
}
