//! Audio Editor waveform generation: decoded off the UI thread, cached per asset, and never run twice at once for
//! the same file — through the real shell, exercising `StudioShell::drive_audio_editor`/`start_wave_decode`.
//!
//! Part of the "fix slow audio import/timeline performance" campaign: the metadata side (`audio_info`) has its own
//! cache tested in `yamaar-app/tests/audio_info_cache.rs`; this covers the other half of the import pipeline, the
//! real-peaks waveform the Audio Editor shows, which is a separate, heavier decode.
use std::path::PathBuf;
use std::time::{Duration, Instant};
use yamaar_app::gui::studio_shell::StudioShell;
use yamaar_core::Obj;
use yamaar_media::{AudioBuffer, SampleFormat};
use yamaar_model::{Asset, Clip, Project, Track, TrackKind};

const RATE: u32 = 44100;
const SECONDS: usize = 20;

struct Rig {
    sh: StudioShell,
    #[allow(dead_code)]
    dir: PathBuf,
}

fn write_wav(dir: &std::path::Path, name: &str, seed: f32) -> PathBuf {
    let n = RATE as usize * SECONDS;
    let mut b = AudioBuffer::new(RATE, 1, n);
    for (i, s) in b.channels[0].iter_mut().enumerate() {
        *s = (i as f32 * 0.01 + seed).sin() * 0.5;
    }
    let path = dir.join(name);
    std::fs::write(
        &path,
        yamaar_media::wav::write(&b, SampleFormat::Pcm16, None).unwrap(),
    )
    .unwrap();
    path
}

/// Two clips (ids 10 and 11, on two different tracks). `same_asset` controls whether clip 11 points at the same
/// file as clip 10 (the cache-hit scenario) or at a second, different file (the no-duplicate-concurrent-job
/// scenario).
fn rig(name: &str, same_asset: bool) -> Rig {
    let dir = std::env::temp_dir().join(format!("yamaar-wavecache-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let a_path = write_wav(&dir, "a.wav", 0.0);
    let b_path = if same_asset {
        a_path.clone()
    } else {
        write_wav(&dir, "b.wav", 1.7)
    };
    let mut p = Project::new("wc", "Wave Cache");
    p.tracks = vec![
        Track::new(1, "Vox A", TrackKind::Audio),
        Track::new(2, "Vox B", TrackKind::Audio),
        Track::new(3, "Master", TrackKind::Master),
    ];
    p.assets.push(Asset {
        id: "a".into(),
        storage: "external".into(),
        path: a_path.to_string_lossy().into(),
        relative_path: "a.wav".into(),
        sample_rate: f64::from(RATE),
        duration_seconds: SECONDS as f64,
        channels: 1,
        raw: Obj::new(),
    });
    p.assets.push(Asset {
        id: "b".into(),
        storage: "external".into(),
        path: b_path.to_string_lossy().into(),
        relative_path: "b.wav".into(),
        sample_rate: f64::from(RATE),
        duration_seconds: SECONDS as f64,
        channels: 1,
        raw: Obj::new(),
    });
    p.clips.push(Clip::new_audio(10, 1, "a", 0.0, 40.0));
    p.clips.push(Clip::new_audio(
        11,
        2,
        if same_asset { "a" } else { "b" },
        0.0,
        40.0,
    ));
    let path = dir.join("song.json");
    std::fs::write(&path, yamaar_project::write_project_string(&p)).unwrap();
    let mut sh = StudioShell::headless(1480, 900).expect("a system font");
    sh.use_config_dir(Some(dir.join("cfg")));
    sh.load_project(path.to_str().unwrap(), false).unwrap();
    sh.pump(Some(Duration::ZERO));
    Rig { sh, dir }
}

impl Rig {
    fn select_only(&mut self, id: i64) {
        for c in self.sh.app.studio.clips.iter_mut() {
            c.selected = c.id == id;
        }
    }
    fn open_editor_on(&mut self, id: i64) {
        self.select_only(id);
        self.sh.app.studio.open_page = 4;
    }
    fn wait_for_wave(&mut self, id: i64, budget: Duration) -> bool {
        let end = Instant::now() + budget;
        loop {
            let have = self
                .sh
                .app
                .studio
                .audioed
                .wave
                .as_ref()
                .is_some_and(|(wid, _)| *wid == id);
            if have {
                return true;
            }
            if Instant::now() >= end {
                return false;
            }
            self.sh.pump(Some(Duration::from_millis(2)));
        }
    }
}

/// The first time a clip's wave is opened, it decodes on a background thread (one pump starts the job, the wave is
/// not ready synchronously), and the completed decode is handed back correctly.
#[test]
fn opening_a_clips_waveform_decodes_in_the_background_and_arrives() {
    let mut r = rig("first-open", true);
    r.open_editor_on(10);
    r.sh.pump(Some(Duration::ZERO));
    assert_eq!(
        r.sh.wave_decode_in_flight_for_test(),
        Some(10),
        "the first request for an uncached asset starts exactly one background decode job for that clip"
    );
    assert!(
        r.wait_for_wave(10, Duration::from_secs(5)),
        "the waveform never arrived: {}",
        r.sh.app.studio.audioed.wave_note
    );
    assert_eq!(
        r.sh.wave_decode_in_flight_for_test(),
        None,
        "the job slot is freed once the decode completes"
    );
}

/// A second clip that references the SAME asset as one already decoded reuses the cached waveform: no new
/// background job is ever started for it, and it is available on the very next pump.
#[test]
fn a_second_clip_sharing_the_same_asset_reuses_the_cached_waveform_without_decoding_again() {
    let mut r = rig("shared-asset", true);
    r.open_editor_on(10);
    assert!(
        r.wait_for_wave(10, Duration::from_secs(5)),
        "clip 10's wave never arrived"
    );

    // Switch to clip 11, which points at the same asset "a". One pump should resolve it immediately from the
    // cache - no in-flight decode job should ever be observed for it.
    r.open_editor_on(11);
    r.sh.pump(Some(Duration::ZERO));
    assert_eq!(
        r.sh.wave_decode_in_flight_for_test(),
        None,
        "a cache hit must not start a background decode job"
    );
    assert!(
        r.sh
            .app
            .studio
            .audioed
            .wave
            .as_ref()
            .is_some_and(|(wid, _)| *wid == 11),
        "clip 11's waveform should be served from the asset cache on the same pump it was requested"
    );
}

/// While a decode is in flight, switching the Audio Editor's selection to a different, also-uncached clip does not
/// spawn a second concurrent decode job: the existing job must finish (or be abandoned) before another starts, so
/// at most one native decode thread is ever running for the editor at a time.
#[test]
fn only_one_waveform_decode_job_runs_at_a_time() {
    let mut r = rig("serialized", false);
    r.open_editor_on(10);
    r.sh.pump(Some(Duration::ZERO));
    let first = r.sh.wave_decode_in_flight_for_test();
    assert_eq!(first, Some(10), "clip 10's decode should have started");

    // Immediately ask for the other, also-uncached clip's wave (a different asset, "b") while 10's job may still
    // be running. The shell must not start a second job on top of the first; the in-flight id stays what it was
    // until that job clears.
    r.open_editor_on(11);
    r.sh.pump(Some(Duration::ZERO));
    let still = r.sh.wave_decode_in_flight_for_test();
    assert!(
        still.is_none() || still == Some(10),
        "a second decode job must never start while one is already running; saw {still:?}"
    );

    // Let everything settle: both clips' waves should eventually be available, one job after another.
    r.open_editor_on(10);
    assert!(
        r.wait_for_wave(10, Duration::from_secs(5)),
        "clip 10's wave never completed"
    );
    r.open_editor_on(11);
    assert!(
        r.wait_for_wave(11, Duration::from_secs(5)),
        "clip 11's wave never completed"
    );
    assert_eq!(r.sh.wave_decode_in_flight_for_test(), None);
}
