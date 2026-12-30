//! CP08az: a recording from armed track to clip (port of the device-free RecordingEngineTests cases): a real recorder
//! writes the take, the session places it, the project gets the clip, the project survives save and reopen, and the
//! recorded file reads back with the exact audio.
use std::path::PathBuf;
use std::time::{Duration, Instant};
use yamaar_engine::recorder::session::*;
use yamaar_engine::recorder::*;
use yamaar_media::SampleFormat;
use yamaar_model::recorded::add_recorded_takes;
use yamaar_model::{Project, Track, TrackKind};

const RATE: f64 = 48000.0;

struct Dir(PathBuf);
impl Dir {
    fn new(tag: &str) -> Dir {
        let d = std::env::temp_dir().join(format!("yamaar-recsess-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        Dir(d)
    }
}
impl Drop for Dir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn project() -> Project {
    let mut p = Project::new("p", "P");
    let mut v = Track::new(1, "Lead: Vox", TrackKind::Audio);
    v.armed = true;
    v.input_channel = 1;
    p.tracks.push(v);
    p
}

/// Records `blocks` blocks of a ramp on input channel 1 of a 2-input device, starting at transport frame `at`.
fn record(p: &Project, dir: &Dir, at: i64, blocks: usize, num_inputs: usize) -> RecordedPass {
    let (inputs, _) = recording_inputs(p, num_inputs, &dir.0).unwrap();
    let rec = Recorder::new();
    rec.start(&inputs, num_inputs, RATE, SampleFormat::Pcm24)
        .unwrap();
    for b in 0..blocks {
        let pos = at + (b * 480) as i64;
        let ch: Vec<f32> = (0..480)
            .map(|i| ((pos + i as i64) % 1000) as f32 / 2000.0)
            .collect();
        let silent = vec![0.0f32; 480];
        rec.capture(&[&silent, &ch], 0, 480, pos, true);
    }
    rec.request_stop();
    rec.capture(&[], 0, 0, 0, false);
    let end = Instant::now() + Duration::from_secs(10);
    while rec.is_busy() {
        assert!(Instant::now() < end, "writer did not finish");
        std::thread::sleep(Duration::from_millis(2));
    }
    let mut passes = rec.take_finished_passes();
    assert_eq!(passes.len(), 1);
    passes.remove(0)
}

#[test]
fn a_take_becomes_a_clip_that_lines_up_and_plays_the_recorded_audio() {
    let dir = Dir::new("clip");
    let mut p = project();
    let pass = record(&p, &dir, 48000, 100, 2); // from beat 2, 48000 frames long
    let mut s = RecordingSession::new(RATE, 120.0, 240, 2.0, -1.0, -1.0);
    let takes = s.deliver_pass(&pass, &p);
    assert_eq!(takes.len(), 1, "{:?}", s.warnings);
    let ids = add_recorded_takes(&mut p, &takes);
    assert_eq!(ids.len(), 1);
    let c = p.clips.iter().find(|c| c.id == ids[0]).unwrap();
    assert_eq!((c.track_id, c.start), (1, 2.0));
    assert!((c.source_offset_seconds - 240.0 / RATE).abs() < 1e-9);
    let asset = p.assets.iter().find(|a| a.id == c.asset_id).unwrap();
    assert!(
        asset.path.ends_with("Lead Vox Take 1.wav"),
        "{}",
        asset.path
    );
    // the file holds the audio of input 2 only (mono), exactly as captured (24-bit)
    let wav = yamaar_media::wav::read(&std::fs::read(&asset.path).unwrap()).unwrap();
    assert_eq!((wav.channels.len(), wav.channels[0].len()), (1, 48000));
    for (i, v) in wav.channels[0].iter().enumerate() {
        let want = ((48000 + i as i64) % 1000) as f32 / 2000.0;
        assert!((v - want).abs() < 1e-6, "frame {i}: {v} vs {want}");
    }
    assert!(s.finished_text(&dir.0).starts_with("Recorded 1 take to "));
}

#[test]
fn a_second_recording_is_a_new_take_in_a_new_file_and_covers_the_first() {
    let dir = Dir::new("second");
    let mut p = project();
    let mut paths = Vec::new();
    for _ in 0..2 {
        let pass = record(&p, &dir, 0, 100, 2);
        let mut s = RecordingSession::new(RATE, 120.0, 0, 0.0, -1.0, -1.0);
        let takes = s.deliver_pass(&pass, &p);
        paths.push(takes[0].path.clone());
        add_recorded_takes(&mut p, &takes);
    }
    assert_ne!(paths[0], paths[1]);
    assert!(paths.iter().all(|f| std::path::Path::new(f).exists()));
    assert_eq!(p.assets.len(), 2);
    // the second take is the same length from the same start: it fully covers the first, which disappears from the timeline
    assert_eq!(p.clips.len(), 1);
    assert_eq!(p.clips[0].asset_id, p.assets[1].id);
}

#[test]
fn punch_records_only_the_range() {
    let dir = Dir::new("punch");
    let mut p = project();
    let pass = record(&p, &dir, 0, 400, 2); // 192000 frames = 8 beats
    let mut s = RecordingSession::new(RATE, 120.0, 0, 0.0, 2.0, 4.0);
    let takes = s.deliver_pass(&pass, &p);
    add_recorded_takes(&mut p, &takes);
    let c = &p.clips[0];
    assert_eq!((c.start, c.length), (2.0, 2.0));
    assert!((c.source_offset_seconds - 1.0).abs() < 1e-9);
}

#[test]
fn an_input_the_device_does_not_have_is_reported_and_nothing_starts() {
    let dir = Dir::new("noinput");
    let mut p = project();
    p.track_mut(1).unwrap().input_channel = 3;
    let e = recording_inputs(&p, 2, &dir.0).unwrap_err();
    assert_eq!(
        e,
        "\"Lead: Vox\" was not recorded: its input (4) is not available on this device."
    );
}

#[test]
fn takes_survive_save_and_reopen_with_their_inputs() {
    let dir = Dir::new("save");
    let mut p = project();
    p.track_mut(1).unwrap().input_stereo = true;
    p.track_mut(1).unwrap().monitor_input = true;
    let pass = record(&p, &dir, 0, 50, 3); // stereo from inputs 2 + 3
    let mut s = RecordingSession::new(RATE, 120.0, 0, 0.0, -1.0, -1.0);
    let takes = s.deliver_pass(&pass, &p);
    add_recorded_takes(&mut p, &takes);
    let file = dir.0.join("song.yamaar");
    yamaar_project::store::save_project(&file, &p).unwrap();
    let back = yamaar_project::store::load_project(&file, "t")
        .unwrap()
        .project;
    let t = back.track(1).unwrap();
    assert_eq!(
        (t.input_channel, t.input_stereo, t.monitor_input),
        (1, true, true)
    );
    assert_eq!(back.clips.len(), 1);
    let a = &back.assets[0];
    assert_eq!(a.channels, 2);
    assert!(std::path::Path::new(&a.path).exists());
}
