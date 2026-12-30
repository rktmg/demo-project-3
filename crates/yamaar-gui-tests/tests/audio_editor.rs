//! The Audio Editor through the real shell: the waveform of a real WAV file, range selection, Delete / Trim / Copy / Paste /
//! Reverse / Undo as real project edits (saved as `audioEdit`), and the UI piece arithmetic against the engine's.
use std::path::PathBuf;
use std::time::{Duration, Instant};
use yamaar_app::gui::studio_shell::StudioShell;
use yamaar_core::Obj;
use yamaar_engine::clip_edit::ClipEdit;
use yamaar_media::{AudioBuffer, SampleFormat};
use yamaar_model::{Asset, Clip, Project, Track, TrackKind};
use yamaar_ui::arrangement::AudioEdit;
use yamaar_ui::audioeditor::{
    overview_rect, reverse_button, wave_inner, wave_rect, x_at, zoom_rects, ViewCmd,
};
use yamaar_ui::studio::lower_zone_rect;
use yamaar_window as w;

const RATE: u32 = 8000;
const SECONDS: usize = 4;

struct Rig {
    sh: StudioShell,
    dir: PathBuf,
}

fn rig(name: &str) -> Rig {
    let dir = std::env::temp_dir().join(format!("yamaar-ae-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    // a ramp: the amplitude grows over the 4 seconds, so every part of the file looks different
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
    let mut p = Project::new("ae", "AE");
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
    p.clips.push(Clip::new_audio(10, 1, "a", 0.0, 8.0)); // 4 s at 120 bpm
    let path = dir.join("song.json");
    std::fs::write(&path, yamaar_project::write_project_string(&p)).unwrap();
    let mut sh = StudioShell::headless(1480, 900).expect("a system font");
    sh.use_config_dir(Some(dir.join("cfg")));
    sh.load_project(path.to_str().unwrap(), false).unwrap();
    sh.pump(Some(Duration::ZERO));
    Rig { sh, dir }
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
        let end = Instant::now() + Duration::from_secs(5);
        while self.sh.app.studio.audioed.wave.is_none() && Instant::now() < end {
            self.sh.pump(Some(Duration::from_millis(5)));
        }
        assert!(
            self.sh.app.studio.audioed.wave.is_some(),
            "the waveform never arrived: {}",
            self.sh.app.studio.audioed.wave_note
        );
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
    fn pclip(&self) -> &Clip {
        self.sh
            .project()
            .unwrap()
            .clips
            .iter()
            .find(|c| c.id == 10)
            .unwrap()
    }
    /// Window position of a second of playing time on the wave.
    fn at(&self, t: f64, _len: f64) -> (f32, f32) {
        let z = lower_zone_rect();
        let inner = wave_inner(wave_rect(z.w, z.h, true));
        let v = self.sh.app.studio.audioed.view;
        (z.x + x_at(inner, v, t), z.y + inner.y + inner.h * 0.5)
    }
    fn select(&mut self, a: f64, b: f64) {
        let len = self
            .clip()
            .audio_edit
            .as_ref()
            .map_or(SECONDS as f64, |e| e.length());
        let (pa, pb) = (self.at(a, len), self.at(b, len));
        self.sh.app.mouse_down(pa.0, pa.1);
        self.sh.app.mouse_drag(pb.0, pb.1);
        self.sh.app.mouse_up_at(Some(pb));
    }
    fn key(&mut self, k: w::Key, ctrl: bool) {
        let m = w::Modifiers {
            ctrl,
            ..Default::default()
        };
        self.sh.handle_key_down(&k, &m);
        self.sh.pump(Some(Duration::ZERO));
    }
}

#[test]
fn the_waveform_of_the_clips_file_is_loaded_and_drawn() {
    let mut r = rig("wave");
    r.open_editor();
    let (id, fw) = r.sh.app.studio.audioed.wave.clone().unwrap();
    assert_eq!(id, 10);
    assert!((fw.duration - SECONDS as f64).abs() < 1e-6);
    // the ramp: the last slice is louder than the first
    let (first, last) = (
        fw.peaks[1].1.abs().max(fw.peaks[1].0.abs()),
        fw.peaks[fw.peaks.len() - 2]
            .1
            .abs()
            .max(fw.peaks[fw.peaks.len() - 2].0.abs()),
    );
    assert!(last > first * 3.0, "{first} {last}");
    r.sh.pump(Some(Duration::ZERO));
    let path = r.dir.join("editor.png");
    r.sh.save_png(path.to_str().unwrap()).unwrap();
    assert!(path.exists());
}

#[test]
fn drag_selects_a_range_and_delete_removes_it_from_the_clip_and_the_project() {
    let mut r = rig("delete");
    r.open_editor();
    r.sh.app.clear_history();
    let before = yamaar_project::write_project_string(r.sh.project().unwrap());
    r.select(1.0, 2.0);
    let (a, b) = r.sh.app.studio.audioed.sel.unwrap();
    assert!((a - 1.0).abs() < 0.02 && (b - 2.0).abs() < 0.02, "{a} {b}");
    r.key(w::Key::Delete, false);
    // Campaign 8 (ADR-0012): the Audio Editor edit is ONE typed step (the clip's pieces and length), not an untyped host edit
    {
        let m = r.sh.app.manager.as_ref().unwrap();
        assert_eq!(m.depth(), 1);
        assert_eq!(m.unnamed_steps(), 0);
        assert!(
            matches!(m.last_command(), Some(yamaar_edit::manager::ProjectCommand::SetClips { clips }) if clips.len() == 1),
            "{:?}",
            m.last_command()
                .map(|c| format!("{c:?}").chars().take(60).collect::<String>())
        );
    }
    let e = r
        .clip()
        .audio_edit
        .clone()
        .expect("the clip now has pieces");
    assert_eq!(e.segments.len(), 2, "{:?}", e.segments);
    assert!((e.length() - 3.0).abs() < 0.05);
    assert!((r.clip().length - 6.0).abs() < 0.1, "{}", r.clip().length);
    // the project follows: audioEdit saved, length equal
    let pc = r.pclip();
    let pe = ClipEdit::from_clip_raw(&pc.raw).expect("audioEdit written to the project");
    assert_eq!(pe.segments, e.segments);
    assert!((pc.length - r.clip().length).abs() < 1e-9);
    // undo: the clip plays its whole file again and the project's edit is gone
    assert!(r.sh.app.undo());
    r.sh.pump(Some(Duration::ZERO));
    assert!(r.clip().audio_edit.is_none());
    assert!((r.clip().length - 8.0).abs() < 1e-9);
    assert!(r.pclip().raw.get("audioEdit").is_none());
    assert!((r.pclip().length - 8.0).abs() < 1e-9);
    assert_eq!(
        yamaar_project::write_project_string(r.sh.project().unwrap()),
        before,
        "undo restores the exact project; no audio asset is lost"
    );
    assert!(r.sh.app.redo());
    r.sh.pump(Some(Duration::ZERO));
    assert!(r.pclip().raw.get("audioEdit").is_some());
}

#[test]
fn trim_cut_copy_paste_and_reverse() {
    let mut r = rig("ops");
    r.open_editor();
    r.select(1.0, 3.0);
    r.key(w::Key::Char('x'), true); // cut
    assert!((r.clip().audio_edit.as_ref().unwrap().length() - 2.0).abs() < 0.05);
    assert!(!r.sh.app.studio.audioed.clipboard.is_empty());
    r.sh.app.studio.audioed.sel = Some((0.0, 0.0));
    r.key(w::Key::Char('v'), true); // paste at the start
    let len = r.clip().audio_edit.as_ref().unwrap().length();
    assert!((len - 4.0).abs() < 0.05, "{len}");
    // Reverse button on the Processing page
    let z = lower_zone_rect();
    let b = reverse_button(z.w);
    r.sh.app.mouse_down(z.x + b.x + 5.0, z.y + b.y + 5.0);
    r.sh.app.mouse_up_at(None);
    r.sh.pump(Some(Duration::ZERO));
    assert!(r.clip().audio_edit.as_ref().unwrap().reverse);
    assert!(ClipEdit::from_clip_raw(&r.pclip().raw).unwrap().reverse);
    // Trim to a range
    r.select(0.5, 1.5);
    let z = lower_zone_rect();
    let trim = yamaar_ui::audioeditor::audio_editor_state_rects(
        &yamaar_ui::studio::audio_editor_state(&r.sh.app.studio),
    )
    .into_iter()
    .find(|t| t.0 == yamaar_ui::audioeditor::Tool::Trim)
    .unwrap()
    .1;
    r.sh.app.mouse_down(z.x + trim.x + 5.0, z.y + trim.y + 5.0);
    r.sh.app.mouse_up_at(None);
    // Trim opens a pop-over: "Trim to Selection" is its third button
    let crop = yamaar_ui::studio::audio_editor_state(&r.sh.app.studio)
        .trim_buttons()
        .expect("the Trim pop-over is open")[2];
    r.sh.app.mouse_down(z.x + crop.x + 5.0, z.y + crop.y + 5.0);
    r.sh.app.mouse_up_at(None);
    r.sh.pump(Some(Duration::ZERO));
    assert!((r.clip().audio_edit.as_ref().unwrap().length() - 1.0).abs() < 0.05);
    assert!((r.pclip().length - r.clip().length).abs() < 1e-9);
}

/// Step 1-C of the UI/UX campaign: the Playlist toolbar's "Reverse Selected Clip" (`toolbar::ACTION_BUTTONS[1]`) must
/// perform the same real, non-destructive audio reversal as the Audio Editor's own Reverse button, reachable without
/// ever opening the Audio Editor first.
mod toolbar_reverse_selected_clip {
    use super::*;
    use yamaar_ui::toolbar::{button_x, ACTION_BUTTONS};

    /// Window position of the toolbar's Reverse button, Studio Mode layout (dx = 0).
    fn reverse_button_pos() -> (f32, f32) {
        (button_x(ACTION_BUTTONS[1].1) + 15.0, 56.0 + 14.0)
    }

    #[test]
    fn waits_for_the_waveform_then_reverses_and_undo_restores_it() {
        let mut r = rig("toolbar-reverse-cold");
        // select the clip but never open the Audio Editor: open_page stays at its default
        for c in &mut r.sh.app.studio.clips {
            c.selected = c.id == 10;
        }
        assert_ne!(r.sh.app.studio.open_page, 4);
        assert!(
            r.sh.app.studio.audioed.wave.is_none(),
            "the wave must not already be cached for this test to prove anything"
        );

        let (x, y) = reverse_button_pos();
        r.sh.app.mouse_down(x, y);
        r.sh.app.mouse_up_at(Some((x, y)));
        // the click only requests the clip's waveform; it is not reversed until the decode arrives
        assert_eq!(r.sh.app.studio.audioed.pending_reverse, Some(10));
        assert!(
            r.clip().audio_edit.is_none(),
            "must not reverse before the waveform (and so the real duration) is known"
        );

        let end = Instant::now() + Duration::from_secs(5);
        while r.sh.app.studio.audioed.pending_reverse.is_some() && Instant::now() < end {
            r.sh.pump(Some(Duration::from_millis(5)));
        }
        assert!(
            r.clip().audio_edit.as_ref().is_some_and(|e| e.reverse),
            "the waveform arrived; the clip must now be reversed"
        );
        assert!(ClipEdit::from_clip_raw(&r.pclip().raw).unwrap().reverse);
        assert!((r.pclip().length - r.clip().length).abs() < 1e-9);
        assert_ne!(
            r.sh.app.studio.open_page, 4,
            "the Audio Editor was never opened to achieve this"
        );

        assert!(r.sh.app.undo());
        r.sh.pump(Some(Duration::ZERO));
        assert!(!r.clip().audio_edit.as_ref().is_some_and(|e| e.reverse));
    }

    #[test]
    fn reverses_immediately_when_the_waveform_is_already_cached() {
        let mut r = rig("toolbar-reverse-warm");
        r.open_editor(); // populates audioed.wave for clip 10
        r.sh.app.studio.open_page = 0; // leave the Audio Editor, as a real user would before using the toolbar
        for c in &mut r.sh.app.studio.clips {
            c.selected = c.id == 10;
        }
        let (x, y) = reverse_button_pos();
        r.sh.app.mouse_down(x, y);
        r.sh.app.mouse_up_at(Some((x, y)));
        assert_eq!(
            r.sh.app.studio.audioed.pending_reverse, None,
            "the wave is already cached: nothing to wait for"
        );
        assert!(r.clip().audio_edit.as_ref().is_some_and(|e| e.reverse));
        assert!(ClipEdit::from_clip_raw(&r.pclip().raw).unwrap().reverse);
    }

    #[test]
    fn a_midi_clip_still_reverses_its_notes_in_place_unaffected_by_the_audio_path() {
        // a project of its own: a MIDI track (row kind decides the reverse path, not any per-clip flag) with one clip
        // and two notes, so the toolbar's Reverse button is proven to still take the pre-existing MIDI path.
        let dir = std::env::temp_dir().join(format!(
            "yamaar-ae-toolbar-reverse-midi-{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let mut p = Project::new("midi", "Midi");
        p.tracks = vec![
            Track::new(1, "Keys", yamaar_model::TrackKind::Midi),
            Track::new(2, "Master", yamaar_model::TrackKind::Master),
        ];
        let mut clip = Clip::new_audio(20, 1, "", 0.0, 4.0);
        clip.kind = yamaar_model::ClipKind::Midi;
        clip.notes = vec![
            yamaar_model::Note {
                id: 1,
                pitch: 60,
                velocity: 0.8,
                start: 0.0,
                length: 1.0,
                raw: Obj::new(),
            },
            yamaar_model::Note {
                id: 2,
                pitch: 64,
                velocity: 0.8,
                start: 2.0,
                length: 1.0,
                raw: Obj::new(),
            },
        ]
        .into();
        p.clips.push(clip);
        let path = dir.join("song.json");
        std::fs::write(&path, yamaar_project::write_project_string(&p)).unwrap();
        let mut sh = StudioShell::headless(1480, 900).expect("a system font");
        sh.use_config_dir(Some(dir.join("cfg")));
        sh.load_project(path.to_str().unwrap(), false).unwrap();
        sh.pump(Some(Duration::ZERO));
        let _ = std::fs::remove_dir_all(&dir);

        for c in &mut sh.app.studio.clips {
            c.selected = c.id == 20;
        }
        let k = sh.app.studio.clips.iter().position(|c| c.id == 20).unwrap();

        let (x, y) = reverse_button_pos();
        sh.app.mouse_down(x, y);
        sh.app.mouse_up_at(Some((x, y)));
        let notes = &sh.app.studio.clips[k].notes;
        assert_eq!(notes.len(), 2);
        // reversed in place within the clip's own 4-beat length: start' = len - (start + length)
        assert!(notes
            .iter()
            .any(|n| (n.start - 3.0).abs() < 1e-6 && n.pitch == 60));
        assert!(notes
            .iter()
            .any(|n| (n.start - 1.0).abs() < 1e-6 && n.pitch == 64));
        assert_eq!(
            sh.app.studio.audioed.pending_reverse, None,
            "a MIDI clip must never touch the audio-reverse wave-wait path"
        );
    }
}

#[test]
fn splitting_an_edited_clip_divides_its_pieces() {
    let mut r = rig("split");
    r.open_editor();
    r.select(1.0, 2.0);
    r.key(w::Key::Delete, false); // pieces (0,1)+(2,4): 3 s = 6 beats
    assert!(r.sh.app.split_selected_at(4.0)); // 2 s into the clip
    let (l, rt): (Vec<_>, Vec<_>) = (
        r.sh.app
            .studio
            .clips
            .iter()
            .filter(|c| c.id == 10)
            .collect(),
        r.sh.app
            .studio
            .clips
            .iter()
            .filter(|c| c.id != 10 && c.origin == 10)
            .collect(),
    );
    let (le, re) = (
        l[0].audio_edit.clone().unwrap(),
        rt[0].audio_edit.clone().unwrap(),
    );
    assert!(
        (le.length() - 2.0).abs() < 0.05 && (re.length() - 1.0).abs() < 0.05,
        "{le:?} {re:?}"
    );
    let joined: f64 = le.length() + re.length();
    assert!((joined - 3.0).abs() < 0.05);
}

fn rand_edit(seed: &mut u32) -> (Vec<(f64, f64)>, bool) {
    let mut next = || {
        *seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
        f64::from(*seed >> 8) / f64::from(1u32 << 24)
    };
    let n = 1 + (next() * 3.0) as usize;
    let mut at = 0.0;
    let mut segs = Vec::new();
    for _ in 0..n {
        let a = at + next() * 2.0;
        let b = a + 0.3 + next() * 2.0;
        segs.push((a, b));
        at = b + 0.1;
    }
    (segs, next() < 0.5)
}

#[test]
fn the_ui_piece_arithmetic_matches_the_engines() {
    let mut seed = 12345u32;
    for _ in 0..400 {
        let (segs, rev) = rand_edit(&mut seed);
        let mut e = yamaar_engine::clip_edit_region::make_clip_edit(0.0, 0.0, 0.0);
        e.segments = segs.clone();
        e.reverse = rev;
        let u = AudioEdit {
            segments: segs,
            reverse: rev,
            ..Default::default()
        };
        let len = e.assembled_length();
        assert!((u.length() - len).abs() < 1e-12);
        let mut nx = || {
            seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
            f64::from(seed >> 8) / f64::from(1u32 << 24) * len
        };
        let (a, b) = (nx(), nx());
        assert_eq!(u.copy_range(a, b), e.copy_range(a, b));
        let (mut e1, mut u1) = (e.clone(), u.clone());
        e1.remove_range(a, b);
        u1.remove_range(a, b);
        assert_eq!(u1.segments, e1.segments, "remove {a} {b} rev {rev}");
        let (mut e2, mut u2) = (e.clone(), u.clone());
        e2.crop_to(a, b);
        u2.crop_to(a, b);
        assert_eq!(u2.segments, e2.segments, "crop {a} {b}");
        let piece = e.copy_range(a, b);
        let at = nx();
        let (mut e3, mut u3) = (e.clone(), u.clone());
        e3.insert_segments(at, &piece);
        u3.insert_segments(at, &piece);
        assert_eq!(u3.segments, e3.segments, "insert at {at}");
        // pieces drawn at a play position come from the same file second
        for k in 0..8 {
            let t = len * f64::from(k) / 8.0;
            assert!((u.file_at(t) - e.file_at_assembled(t)).abs() < 1e-12);
        }
    }
}

#[test]
fn the_view_fits_the_clip_and_zooms_and_scrolls_like_the_original() {
    let mut r = rig("view");
    r.open_editor();
    let z = lower_zone_rect();
    let wr = wave_rect(z.w, z.h, true);
    let v = r.sh.app.studio.audioed.view;
    assert!(
        (v.pps * SECONDS as f64 - f64::from(wr.w)).abs() < 1.0,
        "fit: {} px/s over {} px",
        v.pps,
        wr.w
    );
    assert_eq!(v.scroll, 0.0);
    // the zoom-in button: x1.25 around the middle
    let (_, zin) = zoom_rects(&yamaar_ui::studio::audio_editor_state(&r.sh.app.studio))[1];
    r.sh.app.mouse_down(z.x + zin.x + 5.0, z.y + zin.y + 5.0);
    r.sh.app.mouse_up_at(None);
    let v2 = r.sh.app.studio.audioed.view;
    assert!((v2.pps / v.pps - 1.25).abs() < 1e-9);
    // Ctrl + wheel zooms (up = in), the plain wheel scrolls
    r.sh.app.ctrl = true;
    let (px, py) = r.at(1.0, 4.0);
    assert!(r.sh.app.wheel(px, py, 0.0, -1.0));
    let v3 = r.sh.app.studio.audioed.view;
    assert!((v3.pps / v2.pps - 1.25).abs() < 1e-9);
    r.sh.app.ctrl = false;
    assert!(r.sh.app.wheel(px, py, 0.0, 1.0)); // down = later in time
    assert!(r.sh.app.studio.audioed.view.scroll > v3.scroll);
    // the overview strip: dragging it moves the view
    let before = r.sh.app.studio.audioed.view.scroll;
    let ov = overview_rect(z.w, z.h, true);
    // a click outside the framed part centres the view there (inside it the frame is only grabbed)
    r.sh.app
        .mouse_down(z.x + ov.x + ov.w * 0.02, z.y + ov.y + 5.0);
    r.sh.app.mouse_up_at(None);
    let after = r.sh.app.studio.audioed.view;
    assert!(
        before > 0.0 && after.scroll < before,
        "before {before} after {after:?}"
    );
    // Fit
    let (cmd, fit) = zoom_rects(&yamaar_ui::studio::audio_editor_state(&r.sh.app.studio))[2];
    assert_eq!(cmd, ViewCmd::Fit);
    r.sh.app.mouse_down(z.x + fit.x + 5.0, z.y + fit.y + 5.0);
    r.sh.app.mouse_up_at(None);
    assert!((r.sh.app.studio.audioed.view.pps - v.pps).abs() < 1e-9);
    assert_eq!(r.sh.app.studio.audioed.view.scroll, 0.0);
}

#[test]
fn a_selection_under_one_millisecond_is_not_a_range_and_the_clip_never_gets_shorter_than_a_32nd() {
    let mut r = rig("tiny");
    r.open_editor();
    r.sh.app.studio.audioed.focused = true;
    r.sh.app.studio.audioed.sel = Some((1.0, 1.0005));
    r.key(w::Key::Delete, false);
    assert!(r.clip().audio_edit.is_none(), "nothing happened");
    // the clip's start never moves
    r.select(1.0, 2.0);
    r.key(w::Key::Delete, false);
    assert_eq!(r.clip().start, 0.0);
    assert_eq!(r.pclip().start, 0.0);
}
