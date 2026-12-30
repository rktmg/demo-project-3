//! Cursor feedback for the Audio Editor's waveform and Overview, and the Insert selector field shared by the
//! Audio Editor and the Beat Station / Channel Rack. Sources: `AudioEditorView::WaveView::mouseMove`,
//! `AudioEditorView::Overview`'s constructor, and `InsertSelector`'s constructor (all in
//! `juce-yamaarstudio/Source/Components/AudioEditorView.cpp` and `InsertSelector.cpp`). AUTOMATED headless tests
//! (no display needed): a real decoded WAV file is used so the waveform is actually "ready", matching how
//! `audio_editor_full.rs` sets up its own rig.

use std::path::PathBuf;
use std::time::{Duration, Instant};
use yamaar_app::gui::studio_shell::StudioShell;
use yamaar_core::Obj;
use yamaar_media::{AudioBuffer, SampleFormat};
use yamaar_model::{Asset, Clip, Project, Track, TrackKind};
use yamaar_ui::arrangement::AudioEdit;
use yamaar_ui::audioeditor::{overview_rect, wave_inner, wave_rect, x_at, FADE_HANDLE};
use yamaar_ui::studio::{effective_audio_edit, lower_zone_rect};
use yamaar_ui::Cursor;

const RATE: u32 = 8000;
const SECONDS: usize = 2;

struct Rig {
    sh: StudioShell,
    #[allow(dead_code)]
    dir: PathBuf,
}

fn rig(name: &str) -> Rig {
    let dir = std::env::temp_dir().join(format!("yamaar-aecur-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let n = RATE as usize * SECONDS;
    let mut b = AudioBuffer::new(RATE, 1, n);
    for i in 0..n {
        b.channels[0][i] = (i as f32 / n as f32) * (i as f32 * 0.3).sin();
    }
    std::fs::write(
        dir.join("a.wav"),
        yamaar_media::wav::write(&b, SampleFormat::Pcm16, None).unwrap(),
    )
    .unwrap();
    let mut p = Project::new("aecur", "AECUR");
    p.tracks = vec![
        Track::new(1, "Vox", TrackKind::Audio),
        Track::new(2, "Master", TrackKind::Master),
    ];
    p.assets.push(Asset {
        id: "a".into(),
        storage: "external".into(),
        path: dir.join("a.wav").to_string_lossy().into(),
        relative_path: "a.wav".into(),
        sample_rate: f64::from(RATE),
        duration_seconds: SECONDS as f64,
        channels: 1,
        raw: Obj::new(),
    });
    p.clips.push(Clip::new_audio(10, 1, "a", 0.0, 4.0)); // 2 s at 120 bpm
    let path = dir.join("song.json");
    std::fs::write(&path, yamaar_project::write_project_string(&p)).unwrap();
    let mut sh = StudioShell::headless(1480, 900).expect("a system font");
    sh.use_config_dir(Some(dir.join("cfg")));
    sh.load_project(path.to_str().unwrap(), false).unwrap();
    sh.pump(Some(Duration::ZERO));
    let mut r = Rig { sh, dir };
    r.open_editor();
    r
}

impl Rig {
    fn open_editor(&mut self) {
        let i = self
            .sh
            .app
            .studio
            .clips
            .iter()
            .position(|c| c.id == 10)
            .unwrap();
        for (k, c) in self.sh.app.studio.clips.iter_mut().enumerate() {
            c.selected = k == i;
        }
        self.sh.app.studio.open_page = 4;
        let end = Instant::now() + Duration::from_secs(20);
        while self.sh.app.studio.audioed.wave.is_none() && Instant::now() < end {
            self.sh.pump(Some(Duration::from_millis(5)));
        }
        assert!(self.sh.app.studio.audioed.wave.is_some(), "timed out");
    }
    fn clip(&self) -> &yamaar_ui::arrangement::ArrClip {
        self.sh
            .app
            .studio
            .clips
            .iter()
            .find(|c| c.id == 10)
            .unwrap()
    }
    fn clip_mut(&mut self) -> &mut yamaar_ui::arrangement::ArrClip {
        self.sh
            .app
            .studio
            .clips
            .iter_mut()
            .find(|c| c.id == 10)
            .unwrap()
    }
}

/// Away from a fade handle or a marker, the waveform always shows an I-beam (JUCE's `Drag::Select`); the fade-in
/// and fade-out handles show the horizontal-resize cursor.
#[test]
fn waveform_shows_an_i_beam_away_from_handles_and_resize_on_fade_handles() {
    let mut r = rig("fades");
    let base = effective_audio_edit(&r.sh.app.studio, r.clip()).unwrap();
    r.clip_mut().audio_edit = Some(AudioEdit {
        fade_in: 0.5,
        fade_out: 0.5,
        ..base
    });
    r.sh.pump(Some(Duration::ZERO));

    let z = lower_zone_rect();
    let inner = wave_inner(wave_rect(z.w, z.h, true));
    let st = yamaar_ui::studio::audio_editor_state(&r.sh.app.studio);
    let len = st.len();

    // the middle of the clip, well away from either fade handle
    let (mx, my) = (
        z.x + x_at(inner, st.view, len * 0.5),
        z.y + inner.y + inner.h * 0.5,
    );
    assert_eq!(
        r.sh.app.resize_cursor(mx, my),
        Some(Cursor::IBeam),
        "waveform middle shows an I-beam"
    );

    // the fade-in handle sits at x_at(fade_in); a point within FADE_HANDLE px of it, in the top ruler band
    let fi_x = z.x + x_at(inner, st.view, 0.5) + FADE_HANDLE * 0.5;
    let fi_y = z.y + inner.y + 2.0;
    assert_eq!(
        r.sh.app.resize_cursor(fi_x, fi_y),
        Some(Cursor::ResizeH),
        "fade-in handle shows the horizontal resize cursor"
    );

    let fo_x = z.x + x_at(inner, st.view, len - 0.5) - FADE_HANDLE * 0.5;
    assert_eq!(
        r.sh.app.resize_cursor(fo_x, fi_y),
        Some(Cursor::ResizeH),
        "fade-out handle shows the horizontal resize cursor"
    );
}

/// A warp marker's handle, in the bottom marker strip, shows the horizontal-resize cursor.
#[test]
fn warp_marker_handle_shows_the_horizontal_resize_cursor() {
    let mut r = rig("markers");
    let base = effective_audio_edit(&r.sh.app.studio, r.clip()).unwrap();
    r.clip_mut().audio_edit = Some(AudioEdit {
        warp_markers: vec![(1.0, 2.0)],
        ..base
    });
    r.sh.pump(Some(Duration::ZERO));

    let z = lower_zone_rect();
    let inner = wave_inner(wave_rect(z.w, z.h, true));
    let wave = wave_rect(z.w, z.h, true);
    let st = yamaar_ui::studio::audio_editor_state(&r.sh.app.studio);
    let x = z.x + x_at(inner, st.view, 1.0);
    let y = z.y + wave.y + wave.h - 2.0; // inside the bottom marker strip

    assert_eq!(
        r.sh.app.resize_cursor(x, y),
        Some(Cursor::ResizeH),
        "warp marker handle shows the horizontal resize cursor"
    );
}

/// The Overview scrub strip always shows the "drag to scrub" hand (JUCE's `DraggingHandCursor`, set once in the
/// `Overview` constructor).
#[test]
fn overview_shows_the_drag_to_scrub_hand() {
    let r = rig("overview");
    let z = lower_zone_rect();
    let ov = overview_rect(z.w, z.h, true);
    assert_eq!(
        r.sh.app
            .resize_cursor(z.x + ov.x + ov.w * 0.5, z.y + ov.y + ov.h * 0.5),
        Some(Cursor::Move),
        "Overview shows the drag-to-scrub hand"
    );
}

/// The Audio Editor's own Insert selector field (routing an Unassigned clip to a Mixer insert) shows the
/// vertical-resize cursor whenever it is shown, matching the toolbar BPM/Signature fields and the Beat Station's
/// row selectors — all the same `InsertSelector` widget in JUCE.
#[test]
fn audio_editor_insert_selector_shows_the_vertical_resize_cursor() {
    let r = rig("insertsel");
    let st = yamaar_ui::studio::audio_editor_state(&r.sh.app.studio);
    let Some(ir) = st.insert_rect() else {
        // the layout doesn't show the field at this width; nothing to assert (not a cursor bug)
        return;
    };
    let z = lower_zone_rect();
    assert_eq!(
        r.sh.app
            .resize_cursor(z.x + ir.x + ir.w * 0.5, z.y + ir.y + ir.h * 0.5),
        Some(Cursor::ResizeV),
        "Audio Editor Insert selector shows the vertical resize cursor"
    );
}
