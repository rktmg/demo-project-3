//! The rest of the Audio Editor through the real shell: gain / pitch / fades (sliders and handles), warp markers, source tempo,
//! tempo sync, Normalize, tempo detection, the split knife, play / loop, the spectral view, hover and double click — each
//! checked against what the engine's `editClipAudio` makes of the same change.
use std::path::PathBuf;
use std::time::{Duration, Instant};
use yamaar_app::gui::studio_shell::StudioShell;
use yamaar_core::Obj;
use yamaar_engine::clip_edit::ClipEdit;
use yamaar_engine::clip_edit_apply::edit_clip_audio;
use yamaar_media::{AudioBuffer, SampleFormat};
use yamaar_model::{Asset, Clip, Project, Track, TrackKind};
use yamaar_ui::arrangement::AudioEdit;
use yamaar_ui::audioeditor::{
    audio_editor_state_rects, wave_inner, wave_rect, x_at, zoom_rects, Tool, ViewCmd, MARKER_H,
    RULER_H,
};
use yamaar_ui::audiopages::{controls, Ctl};
use yamaar_ui::studio::{audio_editor_state, lower_zone_rect};

const RATE: u32 = 8000;
const SECONDS: usize = 8;

struct Rig {
    sh: StudioShell,
    dir: PathBuf,
}

fn ramp(b: &mut AudioBuffer) {
    let n = b.frames();
    for i in 0..n {
        b.channels[0][i] = 0.8 * (i as f32 / n as f32) * (i as f32 * 0.3).sin();
    }
}

/// 120 BPM clicks: a decaying 900 Hz burst every half second.
fn clicks(b: &mut AudioBuffer) {
    let period = RATE as usize / 2;
    let n = b.frames();
    let mut p = 0;
    while p < n {
        for k in 0..400.min(n - p) {
            b.channels[0][p + k] += ((k as f32) * 0.7).sin() * (-(k as f32) / 60.0).exp();
        }
        p += period;
    }
}

fn rig(name: &str, build: fn(&mut AudioBuffer)) -> Rig {
    rig_ch(name, 1, build)
}

fn rig_ch(name: &str, channels: usize, build: fn(&mut AudioBuffer)) -> Rig {
    let dir = std::env::temp_dir().join(format!("yamaar-aef-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let n = RATE as usize * SECONDS;
    let mut b = AudioBuffer::new(RATE, channels, n);
    build(&mut b);
    std::fs::write(
        dir.join("a.wav"),
        yamaar_media::wav::write(&b, SampleFormat::Pcm16, None).unwrap(),
    )
    .unwrap();
    let mut p = Project::new("aef", "AEF");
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
        channels: channels as i64,
        raw: Obj::new(),
    });
    p.clips.push(Clip::new_audio(10, 1, "a", 0.0, 16.0)); // 8 s at 120 bpm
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
        self.wait(|r| r.sh.app.studio.audioed.wave.is_some());
    }
    fn wait(&mut self, done: impl Fn(&Rig) -> bool) {
        let end = Instant::now() + Duration::from_secs(20);
        while !done(self) && Instant::now() < end {
            self.sh.pump(Some(Duration::from_millis(5)));
        }
        assert!(done(self), "timed out");
    }
    fn pump(&mut self) {
        self.sh.pump(Some(Duration::ZERO));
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
    fn edit(&self) -> AudioEdit {
        self.clip()
            .audio_edit
            .clone()
            .expect("the clip has an edit")
    }
    fn pedit(&self) -> ClipEdit {
        let c = self
            .sh
            .project()
            .unwrap()
            .clips
            .iter()
            .find(|c| c.id == 10)
            .unwrap();
        ClipEdit::from_clip_raw(&c.raw).expect("audioEdit in the project")
    }
    fn plen(&self) -> f64 {
        self.sh
            .project()
            .unwrap()
            .clips
            .iter()
            .find(|c| c.id == 10)
            .unwrap()
            .length
    }
    fn st(&self) -> yamaar_ui::audioeditor::AudioEditorState {
        audio_editor_state(&self.sh.app.studio)
    }
    fn click_at(&mut self, x: f32, y: f32) {
        self.sh.app.mouse_down(x, y);
        self.sh.app.mouse_up_at(Some((x, y)));
        self.pump();
    }
    fn tool(&mut self, t: Tool) {
        let z = lower_zone_rect();
        let r = audio_editor_state_rects(&self.st())
            .into_iter()
            .find(|(k, _)| *k == t)
            .unwrap()
            .1;
        self.click_at(z.x + r.x + r.w * 0.5, z.y + r.y + r.h * 0.5);
    }
    fn button(&mut self, page: usize, ctl: Ctl) {
        self.sh.app.studio.audioed.inspector_tab = page;
        let z = lower_zone_rect();
        let r = controls(page, z.w)
            .into_iter()
            .find(|(k, _)| *k == ctl)
            .unwrap()
            .1;
        self.click_at(z.x + r.x + r.w * 0.5, z.y + r.y + r.h * 0.5);
    }
    /// Click a slider at value `v` of `lo..hi`.
    fn slider(&mut self, page: usize, ctl: Ctl, lo: f64, hi: f64, v: f64) {
        self.sh.app.studio.audioed.inspector_tab = page;
        let z = lower_zone_rect();
        let r = controls(page, z.w)
            .into_iter()
            .find(|(k, _)| *k == ctl)
            .unwrap()
            .1;
        let x = r.x + ((v - lo) / (hi - lo)) as f32 * r.w;
        let y = r.y + r.h * 0.5;
        self.sh.app.mouse_down(z.x + x, z.y + y);
        self.sh.app.mouse_drag(z.x + x, z.y + y);
        self.sh.app.mouse_up_at(Some((z.x + x, z.y + y)));
        self.pump();
    }
    /// Click the value box of `ctl` on `page`, type `text` and press Enter (or Escape).
    fn type_value(&mut self, page: usize, ctl: Ctl, text: &str, enter: bool) {
        use yamaar_ui::app::AppKey;
        self.sh.app.studio.audioed.inspector_tab = page;
        let z = lower_zone_rect();
        let b = yamaar_ui::audiopages::value_box(ctl, z.w).unwrap();
        self.click_at(z.x + b.x + b.w * 0.5, z.y + b.y + b.h * 0.5);
        assert!(self.sh.app.studio.audioed.field.is_some(), "box opens");
        for ch in text.chars() {
            self.sh.app.text_input(ch);
        }
        self.sh
            .app
            .key(if enter { AppKey::Enter } else { AppKey::Escape });
        self.pump();
    }
    /// Open the Trim pop-over and press its button number `i` (0 Trim Start, 1 Trim End, 2 Trim to Selection, 3 New Clip).
    fn trim_menu(&mut self, i: usize) {
        if self.sh.app.studio.audioed.pop.is_some() {
            self.sh.app.key(yamaar_ui::app::AppKey::Escape);
        }
        self.tool(Tool::Trim);
        let z = lower_zone_rect();
        let b = self.st().trim_buttons().expect("the Trim pop-over is open")[i];
        self.click_at(z.x + b.x + b.w * 0.5, z.y + b.y + b.h * 0.5);
    }
    fn wave_x(&self, t: f64) -> f32 {
        let z = lower_zone_rect();
        let inner = wave_inner(wave_rect(z.w, z.h, true));
        z.x + x_at(inner, self.st().view, t)
    }
    fn wave_y(&self, frac: f32) -> f32 {
        let z = lower_zone_rect();
        let inner = wave_inner(wave_rect(z.w, z.h, true));
        z.y + inner.y + inner.h * frac
    }
    fn click_time(&mut self, t: f64) {
        let (x, y) = (self.wave_x(t), self.wave_y(0.5));
        self.click_at(x, y);
    }
}

fn engine_clip() -> Clip {
    Clip::new_audio(10, 1, "a", 0.0, 16.0)
}

fn near(a: f64, b: f64) -> bool {
    (a - b).abs() < 1e-9
}

#[test]
fn the_mirror_time_maps_match_the_engines_with_random_warp_markers() {
    let mut seed = 99u32;
    let mut next = || {
        seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
        f64::from(seed >> 8) / f64::from(1u32 << 24)
    };
    for _ in 0..300 {
        let n = 1 + (next() * 2.0) as usize;
        let mut segs = Vec::new();
        let mut at = 0.0;
        for _ in 0..n {
            let a = at + next();
            let b = a + 0.5 + next() * 2.0;
            segs.push((a, b));
            at = b + 0.1;
        }
        let mut e = yamaar_engine::clip_edit_region::make_clip_edit(0.0, 0.0, 0.0);
        e.segments = segs.clone();
        e.source_bpm = if next() < 0.2 {
            0.0
        } else {
            60.0 + next() * 100.0
        };
        e.tempo_sync = next() < 0.8;
        e.downbeat_seconds = next();
        let len = e.assembled_length();
        let mut markers = Vec::new();
        for _ in 0..(next() * 4.0) as usize {
            markers.push((next() * len * 1.1, next() * 12.0));
        }
        e.warp_markers = markers.clone();
        let u = AudioEdit {
            segments: segs,
            tempo_sync: e.tempo_sync,
            source_bpm: e.source_bpm,
            warp_markers: markers,
            downbeat: e.downbeat_seconds,
            ..Default::default()
        };
        let bpm = 70.0 + next() * 100.0;
        let m = e.sanitize_markers();
        assert_eq!(u.sanitized_markers(), m);
        assert!(near(u.output_length(bpm), e.output_length(bpm)));
        assert_eq!(u.warp_active(), e.warp_active());
        for k in 0..12 {
            let r = len * f64::from(k) / 11.0;
            assert!(near(u.beat_at_assembled(r), e.beat_at_assembled(&m, r)));
            assert!(near(u.output_at(r, bpm), e.output_at(&m, r, bpm)));
            let t = next() * e.output_length(bpm);
            assert!(near(u.assembled_at(t, bpm), e.assembled_at(&m, t, bpm)));
            let b = next() * 10.0;
            assert!(near(u.assembled_at_beat(b), e.assembled_at_beat(&m, b)));
        }
    }
}

#[test]
fn gain_pitch_and_the_fade_curves_are_sliders_that_make_one_undo_step_each() {
    let mut r = rig("sliders", ramp);
    // gain: halfway along -60..24 is -18 dB
    r.slider(1, Ctl::GainSlider, -60.0, 24.0, -18.0);
    assert!(near(r.edit().gain_db, -18.0), "{}", r.edit().gain_db);
    assert!(
        (r.clip().length - 16.0).abs() < 1e-9,
        "gain keeps the clip length"
    );
    r.slider(1, Ctl::PitchSlider, -24.0, 24.0, 7.0);
    assert!(near(r.edit().pitch, 7.0));
    r.slider(2, Ctl::FadeInCurve, -1.0, 1.0, 0.5);
    r.slider(2, Ctl::FadeOutCurve, -1.0, 1.0, -0.25);
    r.slider(2, Ctl::FadeInLen, 0.0, 8.0, 1.5);
    r.slider(2, Ctl::FadeOutLen, 0.0, 8.0, 0.75);
    r.pump();
    // the engine makes the same edit from the same changes
    let mut c = engine_clip();
    assert!(edit_clip_audio(&mut c, 8.0, 120.0, false, |e| {
        e.gain_db = -18.0;
        true
    }));
    assert!(edit_clip_audio(&mut c, 8.0, 120.0, false, |e| {
        e.pitch_semitones = 7.0;
        true
    }));
    assert!(edit_clip_audio(&mut c, 8.0, 120.0, false, |e| {
        e.fade_in_curve = 0.5;
        true
    }));
    assert!(edit_clip_audio(&mut c, 8.0, 120.0, false, |e| {
        e.fade_out_curve = -0.25;
        true
    }));
    assert!(edit_clip_audio(&mut c, 8.0, 120.0, false, |e| {
        e.fade_in_seconds = 1.5;
        true
    }));
    assert!(edit_clip_audio(&mut c, 8.0, 120.0, false, |e| {
        e.fade_out_seconds = 0.75;
        true
    }));
    assert_eq!(r.pedit(), ClipEdit::from_clip_raw(&c.raw).unwrap());
    assert!((r.plen() - c.length).abs() < 1e-9);
    // six commits = six undo steps (the first undo removes the last one)
    assert!(r.sh.app.undo());
    assert!(near(r.edit().fade_out, 0.0) && near(r.edit().fade_in, 1.5));
    for _ in 0..4 {
        assert!(r.sh.app.undo());
    }
    assert!(near(r.edit().gain_db, -18.0) && near(r.edit().pitch, 0.0));
    assert!(r.sh.app.undo());
    assert!(r
        .clip()
        .audio_edit
        .as_ref()
        .is_none_or(|e| near(e.gain_db, 0.0)));
}

#[test]
fn dragging_a_fade_handle_sets_the_fade_length_in_one_step() {
    let mut r = rig("fadehandle", ramp);
    let z = lower_zone_rect();
    let wave = wave_rect(z.w, z.h, true);
    let y = z.y + wave.y + RULER_H + 7.0;
    // the fade-in handle sits at the left edge (length 0)
    let x0 = r.wave_x(0.0);
    r.sh.app.mouse_down(x0, y);
    let x1 = r.wave_x(2.0);
    r.sh.app.mouse_drag(x1, y);
    // while dragging, the editor shows the value so far
    assert!(r.st().gesture.is_some_and(|g| (g.value - 2.0).abs() < 0.05));
    assert!(
        r.clip().audio_edit.is_none(),
        "nothing is committed before the button is released"
    );
    r.sh.app.mouse_up_at(Some((x1, y)));
    r.pump();
    assert!(
        (r.edit().fade_in - 2.0).abs() < 0.05,
        "{}",
        r.edit().fade_in
    );
    assert!((r.pedit().fade_in_seconds - r.edit().fade_in).abs() < 1e-12);
    // the fade-out handle at the right end
    let (xe, xs) = (r.wave_x(8.0) - 3.0, r.wave_x(6.5));
    r.sh.app.mouse_down(xe, y);
    r.sh.app.mouse_drag(xs, y);
    r.sh.app.mouse_up_at(Some((xs, y)));
    r.pump();
    assert!(
        (r.edit().fade_out - 1.5).abs() < 0.08,
        "{}",
        r.edit().fade_out
    );
    assert!(r.sh.app.undo());
    assert!(near(r.edit().fade_out, 0.0));
}

#[test]
fn source_tempo_sync_markers_and_downbeat_follow_the_engine() {
    let mut r = rig("tempo", ramp);
    // Sync is refused until the source tempo is known
    r.button(3, Ctl::Sync);
    assert!(!r.clip().audio_edit.as_ref().is_some_and(|e| e.tempo_sync));
    assert!(
        r.sh.app.studio.status_message.contains("source tempo"),
        "{}",
        r.sh.app.studio.status_message
    );
    // + : 121 BPM from the project's 120
    r.button(3, Ctl::BpmPlus);
    assert!(near(r.edit().source_bpm, 121.0));
    r.button(3, Ctl::Sync);
    let e = r.edit();
    assert!(e.tempo_sync && e.warp_active());
    // the engine
    let mut c = engine_clip();
    assert!(edit_clip_audio(&mut c, 8.0, 120.0, false, |e| {
        e.source_bpm = 121.0;
        e.warp_markers.clear();
        true
    }));
    assert!(edit_clip_audio(&mut c, 8.0, 120.0, true, |e| {
        e.tempo_sync = true;
        true
    }));
    assert_eq!(r.pedit(), ClipEdit::from_clip_raw(&c.raw).unwrap());
    assert!(
        (r.clip().length - c.length).abs() < 1e-9,
        "{} {}",
        r.clip().length,
        c.length
    );
    assert!((r.plen() - c.length).abs() < 1e-9);
    // the time axis is now the synced length
    let len = r.st().len();
    assert!((len - 8.0 * 121.0 / 120.0).abs() < 1e-6, "{len}");
    // downbeat at the cursor, a marker at the cursor, snapped drag, remove
    r.click_time(2.0);
    r.button(3, Ctl::Downbeat);
    assert!(r.edit().downbeat > 0.0);
    r.click_time(4.0);
    r.button(4, Ctl::MarkerAdd);
    let e = r.edit();
    assert_eq!(e.warp_markers.len(), 1);
    assert_eq!(r.sh.app.studio.audioed.marker, Some(0));
    let at = 4.0;
    let (src, beat) = e.warp_markers[0];
    assert!((e.output_at(src, 120.0) - at).abs() < 0.02);
    assert!(beat > 0.0);
    // drag its handle (the strip at the bottom) later: the beat is snapped to a sixteenth
    let z = lower_zone_rect();
    let wave = wave_rect(z.w, z.h, true);
    let hy = z.y + wave.y + wave.h - MARKER_H * 0.5;
    let (hx, tx) = (r.wave_x(e.output_at(src, 120.0)), r.wave_x(5.0));
    r.sh.app.mouse_down(hx, hy);
    r.sh.app.mouse_drag(tx, hy);
    r.sh.app.mouse_up_at(Some((tx, hy)));
    r.pump();
    let moved = r.edit().warp_markers[0].1;
    assert!(
        ((moved * 4.0).round() - moved * 4.0).abs() < 1e-9,
        "beat {moved} is a sixteenth"
    );
    assert!(
        (moved - 10.0).abs() < 0.3,
        "5 s at 120 BPM is beat 10, got {moved}"
    );
    assert_eq!(r.pedit().warp_markers, r.edit().warp_markers);
    // Snap moves the beats to whole beats; Remove deletes the selected one
    r.button(4, Ctl::MarkerSnap);
    let b = r.edit().warp_markers[0].1;
    assert!((b - b.round()).abs() < 1e-9);
    r.sh.app.studio.audioed.marker = Some(0);
    r.button(4, Ctl::MarkerRemove);
    assert!(r.edit().warp_markers.is_empty());
    // turning sync off gives the clip its own length back
    r.button(3, Ctl::Sync);
    assert!(!r.edit().tempo_sync);
    assert!((r.clip().length - 16.0).abs() < 1e-6, "{}", r.clip().length);
}

#[test]
fn normalize_makes_the_loudest_sample_minus_point_three_db() {
    let mut r = rig("normalize", ramp);
    r.button(1, Ctl::Normalize);
    r.pump();
    let gain = r.edit().gain_db;
    assert!(gain != 0.0, "the gain changed");
    // render with the engine and measure
    let file = yamaar_app::assets::read_audio(&r.dir.join("a.wav")).unwrap();
    let out = r.pedit().apply(&file, 120.0).unwrap();
    let peak = out
        .channels
        .iter()
        .flatten()
        .fold(0.0f32, |m, v| m.max(v.abs()));
    let want = 10f32.powf(-0.3 / 20.0);
    assert!((peak - want).abs() < 2e-3, "peak {peak} want {want}");
    assert!(
        r.sh.app
            .studio
            .status_message
            .starts_with("Normalized: gain "),
        "{}",
        r.sh.app.studio.status_message
    );
    // twice gives the same gain (it starts from the current gain)
    r.button(1, Ctl::Normalize);
    r.pump();
    assert!((r.edit().gain_db - gain).abs() < 0.01);
}

#[test]
fn hq_pitch_toggles_the_clips_anti_aliasing_and_undoes() {
    let mut r = rig("hqpitch", ramp);
    // the clip may have no `audioEdit` yet (or again after the undo): that means off
    let stored = |r: &Rig| {
        let p = r.sh.project().unwrap();
        let c = p.clips.iter().find(|c| c.id == 10).unwrap();
        ClipEdit::from_clip_raw(&c.raw).is_some_and(|e| e.anti_alias_pitch)
    };
    assert!(!stored(&r));
    r.button(1, Ctl::HqPitch);
    r.pump();
    assert!(r.edit().hq_pitch);
    assert!(stored(&r), "stored in the clip's audioEdit");
    assert!(r.sh.app.undo());
    r.pump();
    assert!(!stored(&r));
}

#[test]
fn detect_finds_the_tempo_and_downbeat_of_a_click_track() {
    let mut r = rig("detect", clicks);
    r.button(3, Ctl::Detect);
    // detection runs on a background thread: it may already be finished when we look (release builds), so the
    // test waits for the result instead of asserting that it is still running
    r.wait(|r| !r.st().detecting);
    r.pump();
    let e = r.edit();
    assert!(
        (e.source_bpm - 120.0).abs() < 1.5,
        "detected {}",
        e.source_bpm
    );
    assert!(
        e.downbeat >= 0.0 && e.downbeat < 0.6,
        "downbeat {}",
        e.downbeat
    );
    assert!(e.warp_markers.is_empty());
    assert!(
        r.sh.app.studio.status_message.starts_with("Detected "),
        "{}",
        r.sh.app.studio.status_message
    );
    assert!(near(r.pedit().source_bpm, e.source_bpm));
}

#[test]
fn detect_says_so_when_there_is_no_beat() {
    let mut r = rig("nodetect", |b| {
        for (i, v) in b.channels[0].iter_mut().enumerate() {
            *v = 0.0 * i as f32; // silence: no pulse
        }
    });
    r.button(3, Ctl::Detect);
    r.wait(|r| !r.st().detecting);
    r.pump();
    assert!(r
        .clip()
        .audio_edit
        .as_ref()
        .is_none_or(|e| e.source_bpm == 0.0));
    assert!(
        r.sh.app.studio.status_message.contains("No clear tempo"),
        "{}",
        r.sh.app.studio.status_message
    );
}

#[test]
fn the_knife_cuts_the_clip_at_the_cursor() {
    let mut r = rig("knife", ramp);
    // without a cursor inside the clip the knife does nothing
    r.tool(Tool::Knife);
    assert_eq!(
        r.sh.app
            .studio
            .clips
            .iter()
            .filter(|c| c.row == r.clip().row)
            .count(),
        1
    );
    r.click_time(3.0);
    r.tool(Tool::Knife);
    let row = r.clip().row;
    let mut parts: Vec<_> =
        r.sh.app
            .studio
            .clips
            .iter()
            .filter(|c| c.row == row)
            .cloned()
            .collect();
    assert_eq!(parts.len(), 2);
    parts.sort_by(|a, b| a.start.total_cmp(&b.start));
    assert!(
        (parts[0].length - 6.0).abs() < 0.05 && (parts[1].length - 10.0).abs() < 0.05,
        "{:?}",
        parts.iter().map(|p| p.length).collect::<Vec<_>>()
    );
    assert!((parts[0].length + parts[1].length - 16.0).abs() < 1e-9);
    assert!(r.sh.app.undo());
    assert_eq!(
        r.sh.app
            .studio
            .clips
            .iter()
            .filter(|c| c.row == row)
            .count(),
        1
    );
}

#[test]
fn hover_shows_the_time_and_a_double_click_selects_everything() {
    let mut r = rig("hover", ramp);
    let (x, y) = (r.wave_x(2.5), r.wave_y(0.5));
    assert!(r.sh.app.mouse_move(x, y));
    let st = r.st();
    let z = lower_zone_rect();
    let hx = st.hover.expect("the pointer is over the wave");
    assert!((hx - (x - z.x)).abs() < 1e-3);
    // off the wave: gone
    assert!(r.sh.app.mouse_move(5.0, 5.0));
    assert!(r.st().hover.is_none());
    // double click
    r.sh.app.mouse_down(x, y);
    r.sh.app.mouse_up_at(Some((x, y)));
    r.sh.app.mouse_down(x, y);
    r.sh.app.mouse_up_at(Some((x, y)));
    let sel = r.st().sel.unwrap();
    assert!(near(sel.0, 0.0) && (sel.1 - 8.0).abs() < 1e-6, "{sel:?}");
    // shift-click extends the selection from its start
    r.sh.app.shift = true;
    let x2 = r.wave_x(1.0);
    r.sh.app.mouse_down(x2, y);
    r.sh.app.mouse_up_at(Some((x2, y)));
    r.sh.app.shift = false;
    let sel = r.st().sel.unwrap();
    assert!(near(sel.0, 0.0) && (sel.1 - 1.0).abs() < 0.05, "{sel:?}");
}

#[test]
fn the_spectral_view_is_made_by_the_host_and_follows_edits() {
    let mut r = rig("spectral", clicks);
    let z = lower_zone_rect();
    let btn = zoom_rects(&r.st())
        .into_iter()
        .find(|(c, _)| *c == ViewCmd::Spectral)
        .unwrap()
        .1;
    r.click_at(z.x + btn.x + btn.w * 0.5, z.y + btn.y + btn.h * 0.5);
    assert!(r.st().spectral);
    r.wait(|r| r.st().spectrum.is_some());
    let sp = r.st().spectrum.unwrap();
    assert_eq!(sp.rows, 192);
    assert!(sp.columns > 10 && sp.hop > 0);
    assert!((sp.sample_rate - f64::from(RATE)).abs() < 1e-9);
    // the clicks are loud somewhere, the silence between them is not everywhere loud
    let mx = sp.levels.iter().copied().max().unwrap();
    assert!(
        mx > 100 && sp.levels.iter().any(|&v| v < 50),
        "max level {mx}"
    );
    r.sh.render();
    r.sh.save_png(r.dir.join("spectral.png").to_str().unwrap())
        .unwrap();
    // an edit makes the old spectrum stale and a new one arrives for the new edit
    r.click_time(1.0);
    r.sh.app.studio.audioed.sel = Some((1.0, 2.0));
    r.sh.app.mouse_up_at(None);
    let k = r.edit_key();
    assert!(k);
    r.wait(|r| {
        r.st().spectrum.as_ref().is_some_and(|s| s.columns > 0)
            && !r.sh.app.studio.audioed.spectrum_busy
    });
    // back to the waveform
    r.click_at(z.x + btn.x + btn.w * 0.5, z.y + btn.y + btn.h * 0.5);
    assert!(!r.st().spectral);
}

impl Rig {
    /// Presses Delete in the editor (the selection is removed).
    fn edit_key(&mut self) -> bool {
        self.sh.app.studio.audioed.focused = true;
        let m = yamaar_window::Modifiers::default();
        self.sh.handle_key_down(&yamaar_window::Key::Delete, &m);
        self.pump();
        self.clip().audio_edit.is_some()
    }
}

#[test]
fn play_and_loop_start_and_stop_from_the_toolbar() {
    let mut r = rig("play", ramp);
    r.tool(Tool::Loop);
    assert!(r.st().looping);
    r.tool(Tool::Play);
    r.pump();
    // with an output device it plays; without one (a test machine) the editor says why and is idle again
    let st = r.st();
    if st.playing.is_some() {
        r.tool(Tool::Play);
        r.pump();
        assert!(r.st().playing.is_none(), "Play again stops");
    } else {
        let m = &r.sh.app.studio.status_message;
        assert!(
            m.contains("audio output") || m.contains("Cannot") || m.contains("No audio"),
            "{m}"
        );
    }
    r.tool(Tool::Loop);
    assert!(!r.st().looping);
}

#[test]
fn rendering_with_tempo_markers_fades_and_the_spectral_view_draws() {
    let mut r = rig("draw", clicks);
    r.button(3, Ctl::Detect);
    r.wait(|r| !r.st().detecting);
    r.button(3, Ctl::Sync);
    r.click_time(2.0);
    r.button(4, Ctl::MarkerAdd);
    r.slider(2, Ctl::FadeInLen, 0.0, 8.0, 1.0);
    r.sh.app.studio.audioed.inspector_tab = 4;
    r.sh.render();
    r.sh.save_png(r.dir.join("tempo.png").to_str().unwrap())
        .unwrap();
    assert!(r.dir.join("tempo.png").exists());
}

#[test]
fn a_stereo_file_gets_a_left_and_a_right_lane() {
    let mut r = rig_ch("stereo", 2, |b| {
        for (i, v) in b.channels[0].iter_mut().enumerate() {
            *v = 0.9 * (i as f32 * 0.2).sin(); // left loud
        }
        for (i, v) in b.channels[1].iter_mut().enumerate() {
            *v = 0.1 * (i as f32 * 0.2).sin(); // right quiet
        }
    });
    let fw = r.st().wave.unwrap();
    assert_eq!((fw.channels, fw.lanes.len()), (2, 2));
    let top = |l: &Vec<(f32, f32)>| {
        l.iter()
            .fold(0.0f32, |m, &(a, b)| m.max(a.abs()).max(b.abs()))
    };
    assert!(top(&fw.lanes[0]) > 0.8 && top(&fw.lanes[1]) < 0.15);
    r.sh.render();
    r.sh.save_png(r.dir.join("stereo.png").to_str().unwrap())
        .unwrap();
}

#[test]
fn typed_numbers_in_the_inspector_commit_like_the_sliders_and_clamp() {
    let mut r = rig("typed", ramp);
    r.type_value(1, Ctl::GainSlider, "-6.5", true);
    assert!(near(r.edit().gain_db, -6.5), "{}", r.edit().gain_db);
    r.type_value(1, Ctl::PitchSlider, "99", true);
    assert!(near(r.edit().pitch, 24.0), "clamped to +24");
    r.type_value(2, Ctl::FadeInLen, "1.5", true);
    assert!(near(r.edit().fade_in, 1.5));
    r.type_value(2, Ctl::FadeOutCurve, "-0.25", true);
    assert!(near(r.edit().fade_out_curve, -0.25));
    // Escape drops the typed text; text that is not a number changes nothing
    r.type_value(1, Ctl::GainSlider, "3", false);
    assert!(near(r.edit().gain_db, -6.5));
    r.type_value(1, Ctl::GainSlider, "abc", true);
    assert!(near(r.edit().gain_db, -6.5));
    // the engine makes the same edit
    let mut c = engine_clip();
    assert!(edit_clip_audio(&mut c, 8.0, 120.0, false, |e| {
        e.gain_db = -6.5;
        true
    }));
    assert!(edit_clip_audio(&mut c, 8.0, 120.0, false, |e| {
        e.pitch_semitones = 24.0;
        true
    }));
    assert!(edit_clip_audio(&mut c, 8.0, 120.0, false, |e| {
        e.fade_in_seconds = 1.5;
        true
    }));
    assert!(edit_clip_audio(&mut c, 8.0, 120.0, false, |e| {
        e.fade_out_curve = -0.25;
        true
    }));
    assert_eq!(r.pedit(), ClipEdit::from_clip_raw(&c.raw).unwrap());
    // each typed value is one undo step
    assert!(r.sh.app.undo());
    assert!(near(r.edit().fade_out_curve, 0.0) && near(r.edit().fade_in, 1.5));
}

#[test]
fn a_typed_source_bpm_sets_the_tempo_and_clicking_elsewhere_commits() {
    let mut r = rig("typedbpm", ramp);
    r.type_value(3, Ctl::BpmField, "90", true);
    assert!(near(r.edit().source_bpm, 90.0), "{}", r.edit().source_bpm);
    // an open box commits when the user clicks something else
    r.sh.app.studio.audioed.inspector_tab = 1;
    let z = lower_zone_rect();
    let b = yamaar_ui::audiopages::value_box(Ctl::GainSlider, z.w).unwrap();
    r.click_at(z.x + b.x + b.w * 0.5, z.y + b.y + b.h * 0.5);
    for ch in "-12".chars() {
        r.sh.app.text_input(ch);
    }
    let (x, y) = (z.x + 5.0, z.y + 5.0);
    r.click_at(x, y);
    assert!(r.sh.app.studio.audioed.field.is_none());
    assert!(near(r.edit().gain_db, -12.0), "{}", r.edit().gain_db);
}

#[test]
fn align_bar_and_align_grid_move_the_clip_so_the_downbeat_is_on_the_line() {
    let mut r = rig("align", ramp);
    // refused until the source tempo is known
    r.button(3, Ctl::AlignBar);
    assert!(near(r.clip().start, 0.0));
    r.button(3, Ctl::BpmPlus); // 121 BPM, no sync: the downbeat plays at its own place
    r.click_time(2.9);
    r.button(3, Ctl::Downbeat);
    let d = r.edit().downbeat;
    let down_beat = d * 120.0 / 60.0; // clip starts at beat 0, offset 0
    assert!(down_beat > 5.0 && down_beat < 6.5, "{down_beat}");
    // bar line (4/4): nearest bar is beat 4 or 8
    r.button(3, Ctl::AlignBar);
    // (a start before beat 0 is not allowed: the clip goes to the next line instead, as in `alignClipDownbeat`)
    let mut want = (down_beat / 4.0).round() * 4.0 - down_beat;
    if want < 0.0 {
        want += 4.0 * (-want / 4.0).ceil();
    }
    assert!(near(r.clip().start, want), "{} vs {want}", r.clip().start);
    assert!(r.sh.app.studio.status_message.contains("bar line"));
    // already there: nothing moves, and the message says so
    let s = r.clip().start;
    r.button(3, Ctl::AlignBar);
    assert!(near(r.clip().start, s));
    assert!(r.sh.app.studio.status_message.contains("already"));
    // one undo step
    assert!(r.sh.app.undo());
    assert!(near(r.clip().start, 0.0));
    // Snap Off refuses; 1/4 (one beat) aligns to the beat
    r.sh.app.studio.snap_index = 0;
    r.button(3, Ctl::AlignGrid);
    assert!(near(r.clip().start, 0.0));
    assert!(r.sh.app.studio.status_message.contains("Snap is Off"));
    r.sh.app.studio.snap_index = 3;
    r.button(3, Ctl::AlignGrid);
    let mut want = down_beat.round() - down_beat;
    if want < 0.0 {
        want += (-want).ceil();
    }
    assert!(near(r.clip().start, want), "{} vs {want}", r.clip().start);
}

/// A clip with Tempo Sync (source 121 BPM) and a warp marker: the state the editor used to refuse region commands on.
fn warped_rig(name: &str) -> Rig {
    let mut r = rig(name, ramp);
    r.button(3, Ctl::BpmPlus);
    r.button(3, Ctl::Sync);
    r.click_time(4.0);
    r.button(4, Ctl::MarkerAdd);
    r.click_time(2.0);
    r.button(3, Ctl::Downbeat);
    let e = r.edit();
    assert!(
        e.tempo_sync && e.warp_markers.len() == 1,
        "{e:?} {}",
        r.sh.app.studio.status_message
    );
    r
}

#[test]
fn delete_trim_paste_and_reverse_work_on_a_warped_clip_like_the_engine() {
    let mut r = warped_rig("warpops");
    let before = r.pedit();
    let bpm = 120.0;
    // Delete 1.0 .. 2.5 s (output seconds)
    r.sh.app.studio.audioed.sel = Some((1.0, 2.5));
    r.tool(Tool::Delete);
    let mut want = before.clone();
    let (a, b) = (
        want.assembled_at(&want.warp_markers.clone(), 1.0, bpm),
        want.assembled_at(&want.warp_markers.clone(), 2.5, bpm),
    );
    want.remove_range(a, b);
    let got = r.pedit();
    assert_eq!(got.segments, want.segments);
    assert_eq!(got.warp_markers.len(), want.warp_markers.len());
    for (g, w) in got.warp_markers.iter().zip(&want.warp_markers) {
        assert!(near(g.0, w.0) && near(g.1, w.1), "{g:?} {w:?}");
    }
    assert!(near(got.downbeat_seconds, want.downbeat_seconds));
    assert!(
        (r.plen() - want.output_length(bpm) * bpm / 60.0).abs() < 1e-6,
        "the clip length follows"
    );
    // undo restores everything (one step)
    assert!(r.sh.app.undo());
    r.pump();
    assert_eq!(r.pedit(), before);
    // Trim to 1..3 s
    r.sh.app.studio.audioed.sel = Some((1.0, 3.0));
    r.trim_menu(2);
    let mut want = before.clone();
    let (a, b) = (
        want.assembled_at(&want.warp_markers.clone(), 1.0, bpm),
        want.assembled_at(&want.warp_markers.clone(), 3.0, bpm),
    );
    want.crop_to(a, b);
    let got = r.pedit();
    assert_eq!(got.segments, want.segments);
    assert_eq!(got.warp_markers.len(), want.warp_markers.len());
    assert!(r.sh.app.undo());
    r.pump();
    // Copy then Paste at 5 s
    r.sh.app.studio.audioed.sel = Some((1.0, 2.0));
    r.tool(Tool::Copy);
    r.sh.app.studio.audioed.sel = Some((5.0, 5.0));
    r.tool(Tool::Paste);
    let mut want = before.clone();
    let mk = want.warp_markers.clone();
    let pieces = want.copy_range(
        want.assembled_at(&mk, 1.0, bpm),
        want.assembled_at(&mk, 2.0, bpm),
    );
    let at = want.assembled_at(&mk, 5.0, bpm);
    want.insert_segments(at, &pieces);
    let got = r.pedit();
    assert_eq!(got.segments, want.segments);
    for (g, w) in got.warp_markers.iter().zip(&want.warp_markers) {
        assert!(near(g.0, w.0) && near(g.1, w.1), "{g:?} {w:?}");
    }
    assert!(near(got.downbeat_seconds, want.downbeat_seconds));
    assert!(r.sh.app.undo());
    r.pump();
    // Reverse mirrors the markers and the downbeat
    r.button(1, Ctl::Reverse);
    let mut want = before.clone();
    want.set_reverse(true);
    let got = r.pedit();
    assert!(got.reverse);
    for (g, w) in got.warp_markers.iter().zip(&want.warp_markers) {
        assert!(near(g.0, w.0) && near(g.1, w.1), "{g:?} {w:?}");
    }
    assert!(near(got.downbeat_seconds, want.downbeat_seconds));
    // and back: the very same point
    r.button(1, Ctl::Reverse);
    let back = r.pedit();
    assert!(!back.reverse && near(back.downbeat_seconds, before.downbeat_seconds));
}

#[test]
fn the_knife_cuts_a_warped_clip_without_changing_its_audio() {
    let mut r = warped_rig("warpknife");
    let len0 = r.clip().length;
    r.click_time(3.0);
    r.tool(Tool::Knife);
    let n = r.sh.project().unwrap().clips.len();
    assert_eq!(n, 2, "two clips");
    let total: f64 = r.sh.project().unwrap().clips.iter().map(|c| c.length).sum();
    assert!((total - len0).abs() < 1e-6);
}

/// Give the editor a zone of its own size (as a window of its own would): the layout follows.
fn resize(r: &mut Rig, w: u32, h: u32) {
    r.sh.app.studio.audioed.zone_override = Some((w as f32, h as f32));
    r.sh.render();
    r.pump();
}

fn zone(r: &Rig) -> yamaar_gfx::Rect {
    yamaar_ui::studio::audio_zone_rect(&r.sh.app.studio)
}

fn press_escape(r: &mut Rig) {
    r.sh.app.key(yamaar_ui::app::AppKey::Escape);
    r.pump();
}

#[test]
fn the_trim_menu_has_trim_start_trim_end_trim_to_selection_and_new_clip() {
    let mut r = rig("trimmenu", ramp);
    // Trim Start: removes the audio before the cursor (2 s of the 8)
    r.click_time(2.0);
    r.trim_menu(0);
    assert!((r.plen() - 12.0).abs() < 0.2, "{}", r.plen());
    assert!(r.sh.app.undo());
    r.pump();
    assert!((r.plen() - 16.0).abs() < 1e-9);
    // the pop-over stays open after an action, as the original's does; Escape closes it
    assert!(r.sh.app.studio.audioed.pop.is_some());
    press_escape(&mut r);
    // Trim End: removes the audio after the cursor
    r.click_time(2.0);
    r.trim_menu(1);
    assert!((r.plen() - 4.0).abs() < 0.2, "{}", r.plen());
    assert!(r.sh.app.undo());
    r.pump();
    // New Clip from a selection: a second clip after the last one, on the same track, selected
    r.sh.app.studio.audioed.sel = Some((1.0, 3.0));
    r.trim_menu(3);
    let p = r.sh.project().unwrap();
    assert_eq!(p.clips.len(), 2, "a new clip");
    let n = p.clips.iter().find(|c| c.id != 10).unwrap();
    assert_eq!(n.track_id, 1);
    assert!(
        (n.start - 16.0).abs() < 1e-9 && (n.length - 4.0).abs() < 0.2,
        "{} {}",
        n.start,
        n.length
    );
    assert!(n.name.ends_with("(region)"));
    let e = ClipEdit::from_clip_raw(&n.raw).expect("the region is its own edit");
    assert!((e.segments.iter().map(|s| s.1 - s.0).sum::<f64>() - 2.0).abs() < 0.05);
    // one undo step takes it away again
    assert!(r.sh.app.undo());
    r.pump();
    assert_eq!(r.sh.project().unwrap().clips.len(), 1);
}

#[test]
fn a_narrow_editor_opens_the_pages_as_popovers_and_folds_its_toolbar() {
    let mut r = rig("narrow", ramp);
    resize(&mut r, 650, 274);
    let st = r.st();
    let l = st.layout();
    assert!(!l.inspector_column, "no room for the column: {:?}", st.zone);
    assert!(
        l.shown(yamaar_ui::audiolayout::LItem::FadesMenu)
            || l.shown(yamaar_ui::audiolayout::LItem::EditMenu)
    );
    // the Process menu opens its page under the button; the pop-over has the sliders
    let tool = if l.shown(yamaar_ui::audiolayout::LItem::ProcessMenu) {
        Tool::Process
    } else {
        Tool::Edit
    };
    r.tool(tool);
    assert!(r.sh.app.studio.audioed.pop.is_some());
    let st = r.st();
    let host = st.host().expect("the pop-over hosts the page");
    assert!(host.popover);
    let z = zone(&r);
    let page = r.sh.app.studio.audioed.inspector_tab;
    assert_eq!(page, if tool == Tool::Process { 1 } else { page });
    r.sh.app.studio.audioed.inspector_tab = 1;
    let gain = controls(1, host.page_w())
        .into_iter()
        .find(|(k, _)| *k == Ctl::GainSlider)
        .unwrap()
        .1;
    let x = gain.x + 0.5 * gain.w;
    r.sh.app.mouse_down(z.x + x, z.y + gain.y + gain.h * 0.5);
    r.sh.app
        .mouse_up_at(Some((z.x + x, z.y + gain.y + gain.h * 0.5)));
    r.pump();
    assert!(near(r.edit().gain_db, -18.0), "{}", r.edit().gain_db);
    // Escape closes the pop-over; a click outside closes it without touching the waveform
    press_escape(&mut r);
    assert!(r.sh.app.studio.audioed.pop.is_none());
    r.tool(tool);
    assert!(r.sh.app.studio.audioed.pop.is_some());
    let sel = r.sh.app.studio.audioed.sel;
    let wr = wave_rect(z.w, z.h, true);
    let (wx, wy) = (z.x + wr.x + 100.0, z.y + wr.y + wr.h * 0.6);
    r.click_at(wx, wy);
    assert!(r.sh.app.studio.audioed.pop.is_none());
    assert_eq!(
        r.sh.app.studio.audioed.sel, sel,
        "the click only closed the pop-over"
    );
    // the same menu again closes it (a toggle)
    r.tool(tool);
    assert!(r.sh.app.studio.audioed.pop.is_some());
    r.tool(tool);
    assert!(r.sh.app.studio.audioed.pop.is_none());
}

#[test]
fn the_view_menu_replaces_the_zoom_buttons_when_the_toolbar_is_folded() {
    use yamaar_ui::audiolayout::LItem;
    let mut r = rig("viewmenu", ramp);
    // find a window width where the zoom buttons are folded into the View menu
    let mut found = false;
    for w in (480..=900).step_by(20) {
        resize(&mut r, w, 290);
        if r.st().layout().shown(LItem::ZoomMenu) {
            found = true;
            break;
        }
    }
    assert!(found, "a narrow enough window folds the zoom buttons");
    let st = r.st();
    assert!(!st.layout().shown(LItem::ZoomIn) && !st.layout().shown(LItem::ViewToggle));
    let z = zone(&r);
    let menu = zoom_rects(&st)
        .into_iter()
        .find(|(c, _)| *c == ViewCmd::Menu)
        .unwrap()
        .1;
    r.click_at(z.x + menu.x + menu.w * 0.5, z.y + menu.y + menu.h * 0.5);
    let items = r.st().view_items();
    assert_eq!(items.len(), 5);
    // Spectral from the menu turns the spectral view on and closes the menu
    let spectral = items
        .iter()
        .find(|(i, _)| *i == yamaar_ui::audioeditor::ViewItem::Spectral)
        .unwrap()
        .1;
    r.click_at(z.x + spectral.x + 20.0, z.y + spectral.y + spectral.h * 0.5);
    assert!(r.sh.app.studio.audioed.spectral && r.sh.app.studio.audioed.pop.is_none());
    // Zoom in from the menu: x1.25
    let v = r.sh.app.studio.audioed.view;
    r.click_at(z.x + menu.x + menu.w * 0.5, z.y + menu.y + menu.h * 0.5);
    let zin = r.st().view_items()[0].1;
    r.click_at(z.x + zin.x + 20.0, z.y + zin.y + zin.h * 0.5);
    let v2 = r.sh.app.studio.audioed.view;
    assert!((v2.pps / v.pps - 1.25).abs() < 1e-9, "{} {}", v.pps, v2.pps);
}

#[test]
fn the_settings_column_toggle_hides_and_shows_the_column_in_a_wide_editor() {
    use yamaar_ui::audiolayout::LItem;
    let mut r = rig("coltoggle", ramp);
    resize(&mut r, 1100, 400);
    let st = r.st();
    assert!(st.layout().inspector_column && st.layout().shown(LItem::InspectorToggle));
    let z = zone(&r);
    let t = zoom_rects(&st)
        .into_iter()
        .find(|(c, _)| *c == ViewCmd::Inspector)
        .unwrap()
        .1;
    r.click_at(z.x + t.x + t.w * 0.5, z.y + t.y + t.h * 0.5);
    let st = r.st();
    assert!(!st.layout().inspector_column);
    assert_eq!(
        st.layout().wave.w as f32,
        st.zone.0,
        "the waveform takes the width"
    );
    // with the column hidden the Process menu opens a pop-over
    r.tool(Tool::Process);
    assert!(r.sh.app.studio.audioed.pop.is_some());
}

#[test]
fn the_folded_toolbar_and_the_popovers_draw() {
    let mut r = rig("drawnarrow", ramp);
    resize(&mut r, 480, 250);
    r.tool(Tool::Edit);
    r.sh.render();
    r.sh.save_png(r.dir.join("narrow-settings.png").to_str().unwrap())
        .unwrap();
    press_escape(&mut r);
    r.sh.app.studio.audioed.sel = Some((1.0, 3.0));
    r.tool(Tool::Trim);
    r.sh.render();
    r.sh.save_png(r.dir.join("narrow-trim.png").to_str().unwrap())
        .unwrap();
    assert!(r.dir.join("narrow-trim.png").exists());
    println!("PNG-DIR {}", r.dir.display());
}
