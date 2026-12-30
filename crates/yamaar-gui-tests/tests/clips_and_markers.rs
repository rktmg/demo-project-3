//! Audio clips and arrangement markers through the real shell: the waveform is the file's, a trimmed or split clip keeps its place
//! in the file when it is edited, the crossfade keeps the loudness, and markers are the same in both modes.

use std::path::PathBuf;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;
use yamaar_app::gui::studio_shell::StudioShell;
use yamaar_core::Obj;
use yamaar_engine::{render_project, MemorySources, RenderSettings};
use yamaar_media::AudioBuffer;
use yamaar_model::{markers, Asset, Clip, Project, Track, TrackKind};
use yamaar_ui::app::AppKey;
use yamaar_ui::arrangement::{clip_rect, crossfade_pairs, ClipWave};
use yamaar_ui::studio::arrangement_rows;

const RATE: u32 = 48000;
/// The arrangement's origin and the middle of the ruler.
const ARR: (f32, f32) = (550.0, 144.0);
const RULER_Y: f32 = 130.0;

struct Rig {
    sh: StudioShell,
    dir: PathBuf,
    file: AudioBuffer,
}

impl Drop for Rig {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

/// Four seconds whose level says where in the file a sample is: 0.1, 0.2, 0.3 ... for each half second.
fn stairs() -> AudioBuffer {
    let v: Vec<f32> = (0..4 * RATE as usize)
        .map(|i| 0.1 * (1 + i / (RATE as usize / 2)) as f32)
        .collect();
    AudioBuffer {
        sample_rate: RATE,
        channels: vec![v.clone(), v],
    }
}

/// One audio track at 120 BPM (a beat is half a second) with `clips` = (id, start, offset in the file, length), all in beats.
fn rig(clips: &[(i64, f64, f64, f64)]) -> Rig {
    static N: AtomicUsize = AtomicUsize::new(0);
    let n = N.fetch_add(1, Ordering::Relaxed);
    let dir = std::env::temp_dir().join(format!("yamaar-clips-{n}-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let file = stairs();
    let wav = yamaar_media::wav::write(&file, yamaar_media::SampleFormat::Float32, None).unwrap();
    std::fs::write(dir.join("a.wav"), wav).unwrap();
    let mut p = Project::new("p", "P");
    p.version = yamaar_project::migrate::TARGET_VERSION;
    p.settings.bpm = 120.0;
    p.tracks = vec![
        Track::new(1, "Audio 1", TrackKind::Audio),
        Track::new(100, "Master", TrackKind::Master),
    ];
    p.assets.push(Asset {
        id: "a".into(),
        storage: "external".into(),
        path: dir.join("a.wav").to_string_lossy().into(),
        relative_path: "a.wav".into(),
        sample_rate: f64::from(RATE),
        duration_seconds: 4.0,
        channels: 2,
        raw: Obj::new(),
    });
    for &(id, start, offset, length) in clips {
        let mut c = Clip::new_audio(id, 1, "a", start, length);
        c.source_offset_seconds = offset * 0.5;
        c.beat_lab_lane = 1;
        p.clips.push(c);
    }
    let path = dir.join("song.json");
    std::fs::write(&path, yamaar_project::write_project_string(&p)).unwrap();
    let mut sh = StudioShell::headless(1480, 900).expect("a system font");
    sh.use_config_dir(Some(dir.join("cfg")));
    sh.load_project(path.to_str().unwrap(), true).unwrap();
    sh.pump(Some(Duration::ZERO));
    sh.app.clear_history();
    Rig { sh, dir, file }
}

impl Rig {
    fn p(&self) -> &Project {
        self.sh.project().unwrap()
    }
    fn pump(&mut self) {
        self.sh.pump(Some(Duration::ZERO));
    }
    fn click(&mut self, x: f32, y: f32) {
        self.sh.app.mouse_down(x, y);
        self.sh.app.mouse_up_at(Some((x, y)));
        self.pump();
    }
    fn x(&self, beat: f64) -> f32 {
        let v = &self.sh.app.studio.view;
        ARR.0 + (beat * v.ppb - v.scroll_x) as f32
    }
    /// The middle of the visible head of clip `id`, `beat` beats after its start.
    fn on_clip(&self, id: i64, beat: f64) -> (f32, f32) {
        let st = &self.sh.app.studio;
        let c = st.clips.iter().find(|c| c.id == id).unwrap();
        let r = clip_rect(&st.view, &arrangement_rows(st)[c.row], c);
        (self.x(c.start + beat), ARR.1 + r.y + 6.0)
    }
    /// Right-clicks and picks an entry (or an entry of a sub menu, "Menu > Entry").
    fn menu(&mut self, at: (f32, f32), entry: &str) {
        assert!(self.sh.app.context_click(at.0, at.1));
        for name in entry.split(" > ") {
            let items = self.sh.app.open_menu_levels();
            let found = items.iter().rfind(|i| i.0 == name);
            let r = found
                .unwrap_or_else(|| panic!("no {name:?} in {items:?}"))
                .1;
            let (x, y) = (r.x + r.w * 0.5, r.y + r.h * 0.5);
            self.sh.app.mouse_move(x, y);
            if entry.ends_with(name) {
                self.click(x, y);
            }
        }
    }
    fn undo(&mut self) {
        assert!(self.sh.app.undo());
        self.pump();
    }
    /// The left channel of the project as the engine plays it.
    fn render(&self) -> Vec<f32> {
        let mut src = MemorySources::new();
        src.insert("a", self.file.clone());
        let set = RenderSettings {
            sample_rate: RATE,
            tail_seconds: 0.0,
            ..Default::default()
        };
        let r = render_project(self.p(), &src, &set);
        assert!(r.warnings.is_empty(), "{:?}", r.warnings);
        r.audio.channels[0].clone()
    }
    /// The level at `beat`, in steps of the file (3 = the third half second of the file plays).
    fn step(&self, beat: f64) -> f32 {
        let v = self.render()[(beat * f64::from(RATE) * 0.5) as usize];
        (v * 100.0).round() / 10.0
    }
}

#[test]
fn a_clip_shows_the_waveform_of_its_file_and_says_when_the_file_is_missing() {
    let mut r = rig(&[(10, 0.0, 0.0, 4.0), (11, 4.0, 4.0, 4.0)]);
    r.sh.finish_clip_waves();
    let waves = &r.sh.app.studio.clip_waves;
    for id in [10, 11] {
        let Some(ClipWave::Ready(w)) = waves.get(&id) else {
            panic!("{:?}", waves.get(&id))
        };
        assert!((w.duration - 4.0).abs() < 1e-6);
    }
    // the drawn height follows the file: clip 11 plays the louder second half
    r.sh.render();
    let height = |r: &Rig, beat: f64| {
        let st = &r.sh.app.studio;
        let rect = clip_rect(&st.view, &arrangement_rows(st)[0], &st.clips[0]);
        let (px, _) = r.sh.to_device(r.x(beat), 0.0);
        let bright = |y: i32| {
            (0..2).any(|d| {
                let stride = r.sh.canvas.device_size().0 as usize;
                let p = r.sh.canvas.pixels()[y as usize * stride + (px + d) as usize];
                (p >> 16 & 255) + (p >> 8 & 255) + (p & 255) > 330
            })
        };
        let (_, top) = r.sh.to_device(0.0, ARR.1 + rect.y + 16.0);
        let (_, bottom) = r.sh.to_device(0.0, ARR.1 + rect.bottom() - 2.0);
        // the file is a constant level at any moment: its line stands above the middle of the clip
        let line = (top..bottom).find(|&y| bright(y)).expect("a waveform");
        (top + bottom) / 2 - line
    };
    let (quiet, loud) = (height(&r, 0.5), height(&r, 7.5));
    assert!(quiet > 0 && loud > quiet * 3, "{quiet} {loud}");
    // a file that is not there
    std::fs::remove_file(r.dir.join("a.wav")).unwrap();
    let song = r.dir.join("song.json");
    let mut sh = StudioShell::headless(1480, 900).unwrap();
    sh.load_project(song.to_str().unwrap(), true).unwrap();
    sh.finish_clip_waves();
    assert!(matches!(
        sh.app.studio.clip_waves.get(&10),
        Some(ClipWave::Missing)
    ));
}

#[test]
fn the_second_half_of_a_split_clip_keeps_its_place_in_the_file_when_it_is_edited() {
    let mut r = rig(&[(10, 0.0, 0.0, 6.0)]);
    r.sh.app.studio.view.playhead_beats = 2.0;
    let at = r.on_clip(10, 1.0);
    r.menu(at, "Split at playhead");
    assert_eq!(r.p().clips.len(), 2);
    assert_eq!((r.step(2.5), r.step(5.5)), (3.0, 6.0));
    // the first edit in the Audio Editor: a gain change of the right part
    let right = r.p().clips.iter().max_by_key(|c| c.id).unwrap().id;
    let at = r.on_clip(right, 1.0);
    r.click(at.0, at.1);
    r.menu(at, "Reverse");
    for _ in 0..500 {
        r.pump();
        std::thread::sleep(Duration::from_millis(2));
        if r.p().clips.iter().any(|c| c.raw.get("audioEdit").is_some()) {
            break;
        }
    }
    // reversed: steps 6 5 4 3 of the file, not something further on
    let heard: Vec<f32> = (0..4).map(|k| r.step(2.5 + f64::from(k))).collect();
    assert_eq!(heard, [6.0, 5.0, 4.0, 3.0]);
}

#[test]
fn an_edited_clip_whose_left_edge_was_dragged_in_splits_where_it_is_cut() {
    let mut r = rig(&[(10, 0.0, 0.0, 6.0), (11, 5.0, 0.0, 3.0)]);
    let at = r.on_clip(10, 1.0);
    r.click(at.0, at.1);
    r.menu(at, "Crossfade overlap"); // clip 10 now has an edit of its own
    let i =
        r.sh.app
            .studio
            .clips
            .iter()
            .position(|c| c.id == 10)
            .unwrap();
    let c = &mut r.sh.app.studio.clips[i];
    (c.start, c.length, c.trim_beats) = (2.0, 4.0, 2.0);
    r.sh.app.sync_to_model();
    assert_eq!((r.step(2.5), r.step(4.5)), (3.0, 5.0));
    r.sh.app.studio.view.playhead_beats = 4.0;
    let at = r.on_clip(10, 1.0);
    r.click(at.0, at.1);
    r.menu(at, "Split at playhead");
    assert_eq!(r.p().clips.len(), 3);
    assert_eq!((r.step(2.5), r.step(4.5)), (3.0, 5.0));
}

#[test]
fn a_crossfade_keeps_the_level_of_two_clips_in_one_undo_step() {
    // 11 begins two beats before 10 ends; both are trimmed parts of the file at the same step
    let mut r = rig(&[(10, 0.0, 1.0, 4.0), (11, 2.0, 2.0, 5.0)]);
    assert!(
        (r.step(3.5) - (5.0 + 4.0)).abs() < 0.05,
        "both play in full"
    );
    let before = yamaar_project::write_project_string(r.p());
    let at = r.on_clip(10, 1.0);
    r.click(at.0, at.1);
    r.menu(at, "Crossfade overlap");
    let out = r.render();
    let level = |beat: f64| out[(beat * 24_000.0) as usize] * 10.0;
    // file steps: clip 10 plays 2 + beat, clip 11 plays 3 + (beat - 2)
    for (beat, a, b) in [(2.25, 4.0, 3.0), (3.0, 5.0, 4.0), (3.75, 5.0, 4.0)] {
        let x = (beat - 2.0) / 2.0;
        let k = 1.0 + 3.0 * 0.257;
        let g = |x: f64| 1.0 - (1.0 - x).powf(k);
        assert!((g(x).powi(2) + g(1.0 - x).powi(2) - 1.0).abs() < 0.03);
        let want = a * g(1.0 - x) + b * g(x);
        assert!(
            (f64::from(level(beat)) - want).abs() < 0.02,
            "{beat}: {} {want}",
            level(beat)
        );
    }
    assert!((level(1.5) - 3.0).abs() < 0.01 && (level(4.5) - 5.0).abs() < 0.01);
    let places =
        |p: &Project| -> Vec<(f64, f64)> { p.clips.iter().map(|c| (c.start, c.length)).collect() };
    assert_eq!(places(r.p()), [(0.0, 4.0), (2.0, 5.0)]);
    r.undo();
    assert_eq!(yamaar_project::write_project_string(r.p()), before);
}

#[test]
fn only_clips_that_cross_on_one_track_can_be_crossfaded() {
    let r = rig(&[
        (1, 0.0, 0.0, 4.0),
        (2, 3.0, 0.0, 4.0),
        (3, 3.5, 0.0, 1.0),
        (4, 7.0, 0.0, 1.0),
    ]);
    let clips = &r.sh.app.studio.clips;
    let ids = |chosen: &[usize]| -> Vec<(i64, i64)> {
        let v = crossfade_pairs(clips, chosen);
        v.iter()
            .map(|&(a, b, _)| (clips[a].id, clips[b].id))
            .collect()
    };
    assert_eq!(ids(&[0]), [(1, 2), (1, 3)]);
    assert_eq!(
        ids(&[1]),
        [(1, 2)],
        "3 lies inside 2, and 4 only touches it"
    );
    assert_eq!(ids(&[0, 2]), [(1, 3)]);
    assert!(ids(&[3]).is_empty() && ids(&[]).is_empty());
}

#[test]
fn a_marker_is_set_moved_renamed_looped_and_deleted_on_the_ruler() {
    let mut r = rig(&[(10, 0.0, 0.0, 4.0)]);
    let clean = yamaar_project::write_project_string(r.p());
    let names = |r: &Rig| -> Vec<(f64, String)> {
        let v = markers::all(r.p());
        assert_eq!(v, r.sh.app.studio.markers, "the view shows the project");
        v.into_iter().map(|m| (m.beat, m.name)).collect()
    };
    r.menu((r.x(8.2), RULER_Y), "Add marker here > Verse");
    r.menu((r.x(0.1), RULER_Y), "Add marker here > Intro");
    r.menu((r.x(16.0), RULER_Y), "Add marker here > Other name...");
    for ch in "Hook".chars() {
        r.sh.app.text_input(ch);
    }
    r.sh.app.key(AppKey::Enter);
    r.pump();
    let all = [
        (0.0, "Intro".to_string()),
        (8.0, "Verse".into()),
        (16.0, "Hook".into()),
    ];
    assert_eq!(names(&r), all);
    // a click on the tag goes there, a drag moves it as one step
    let tag = (r.x(8.0) + 22.0, RULER_Y);
    r.click(tag.0, tag.1);
    assert_eq!(r.sh.app.studio.view.playhead_beats, 8.0);
    // (a second press on the same spot would be a double click)
    let tag = (tag.0 + 6.0, tag.1);
    let to = tag.0 + r.x(12.0) - r.x(8.0);
    r.sh.app.mouse_down(tag.0, tag.1);
    r.sh.app.mouse_drag(tag.0 + 30.0, tag.1);
    r.sh.app.mouse_drag(to, tag.1);
    assert!(!r.sh.app.undo(), "a held marker is not pulled away");
    r.sh.app.mouse_up_at(Some((to, tag.1)));
    r.pump();
    assert_eq!(names(&r)[1], (12.0, "Verse".into()));
    r.undo();
    assert_eq!(names(&r), all);
    // onto another marker: refused, nothing moves
    let tag = (tag.0 + 6.0, tag.1);
    r.sh.app.mouse_down(tag.0, tag.1);
    r.sh.app.mouse_drag(tag.0 + r.x(16.0) - r.x(8.0), tag.1);
    r.sh.app.mouse_up_at(None);
    r.pump();
    assert_eq!(names(&r), all);
    let said = &r.sh.app.studio.status_message;
    assert!(said.contains("Hook"), "{said}");
    // the menu of a marker
    r.menu(tag, "Loop this section");
    let v = r.sh.app.studio.view.clone();
    assert_eq!((v.loop_on, v.loop_start, v.loop_end), (true, 8.0, 16.0));
    let tag = (tag.0 - 18.0, tag.1);
    r.click(tag.0, tag.1);
    r.click(tag.0, tag.1);
    assert_eq!(r.sh.app.prompt_text(), Some("Verse"), "a double click");
    for _ in 0..5 {
        r.sh.app.key(AppKey::Backspace);
    }
    r.sh.app.text_input('A');
    r.sh.app.key(AppKey::Enter);
    r.pump();
    assert_eq!(names(&r)[1].1, "A");
    // saved with the project, and gone without a trace
    let text = yamaar_project::write_project_string(r.p());
    assert!(text.contains("arrangementMarkers"));
    for beat in [0.0, 8.0, 16.0] {
        r.menu((r.x(beat) + 22.0, RULER_Y), "Delete marker");
    }
    assert!(names(&r).is_empty());
    let end = yamaar_project::write_project_string(r.p());
    assert!(!end.contains("arrangementMarkers") && !clean.contains("arrangementMarkers"));
}

#[test]
fn every_new_sub_menu_opens_and_works_with_the_mouse() {
    use yamaar_model::ids::InsertNo;
    use yamaar_ui::studio::{lower_zone_rect, mixer_strips};
    let mut r = rig(&[(10, 0.0, 0.0, 4.0)]);
    let at = r.on_clip(10, 1.0);
    r.click(at.0, at.1);
    r.menu(at, "Mixer Insert > Insert 1");
    let insert = |r: &Rig| r.p().clips[0].insert_index;
    assert_eq!(insert(&r), 1);
    // "+ Add Plugin" of the Plugins tab, for the track and for the Insert beside it in the same mixer
    for (strip, tag) in [("Audio 1", "limiter"), ("Insert 1", "chorus")] {
        r.sh.app.studio.open_page = 0;
        r.pump();
        let z = lower_zone_rect();
        let k = mixer_strips(&r.sh.app.studio)
            .0
            .iter()
            .position(|s| s.name == strip)
            .unwrap();
        r.click(
            z.x + k as f32 * yamaar_ui::mixer::STRIP_W + 40.0,
            z.y + 14.0,
        );
        r.sh.app.studio.open_page = 3;
        r.pump();
        let add = yamaar_ui::plugins::add_button();
        r.click(z.x + add.x + add.w * 0.5, z.y + add.y + add.h * 0.5);
        let kit = yamaar_fxparams::kit::find(tag).unwrap();
        let entry = format!("{} ({})", kit.name, kit.kind);
        for name in ["More effects", &entry] {
            let items = r.sh.app.open_menu_levels();
            let found = items.iter().rfind(|i| i.0 == name);
            let q = found
                .unwrap_or_else(|| panic!("no {name:?} in {items:?}"))
                .1;
            r.sh.app.mouse_move(q.x + q.w * 0.5, q.y + q.h * 0.5);
            if name == entry {
                r.click(q.x + q.w * 0.5, q.y + q.h * 0.5);
            }
        }
        let p = r.p();
        let tags = |t: &Track| -> Vec<String> {
            t.effects.iter().map(|e| e.kind.tag().to_string()).collect()
        };
        let got = if strip == "Audio 1" {
            tags(p.track(1).unwrap())
        } else {
            let ch = yamaar_model::routing::ChannelRef::Insert(InsertNo::new(1).unwrap().get());
            tags(yamaar_model::strip::strip(p, ch).unwrap())
        };
        assert_eq!(got, [tag], "{strip}");
    }
    // the swing of a pattern, from its chip
    r.sh.app
        .apply_command(yamaar_edit::manager::ProjectCommand::AddPattern)
        .unwrap();
    r.sh.app.studio.open_page = 5;
    r.pump();
    let z = lower_zone_rect();
    let names: Vec<String> = {
        let all = &r.sh.app.studio.rack.patterns;
        all.iter().map(|p| p.name.clone()).collect()
    };
    let chip = yamaar_ui::beatstation::chip_rects_from(&names, 0)[0];
    r.menu((z.x + chip.x + 6.0, z.y + chip.y + 6.0), "Swing > 50 %");
    let rack = yamaar_model::rack::Rack::read(&r.p().raw).unwrap();
    assert_eq!(rack.patterns[0].swing(), 0.5);
}
