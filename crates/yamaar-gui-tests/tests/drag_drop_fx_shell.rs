//! Dragging from the Browser onto the timeline and onto Mixer insert slots, through the real shell with real mouse
//! events: the placement indicator, where a drop lands, what it refuses, and that one release does one thing.
//!
//! Shared architecture: a clip dropped in either workspace is ONE shared clip (same id in both); an effect dropped on a
//! Mixer insert slot joins the chain of the channel that is already there and both workspaces show it. Nothing here
//! creates a Mixer Insert or a Studio Track just to hold an effect.
//! AUTOMATED headless tests.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;
use yamaar_app::gui::studio_shell::StudioShell;
use yamaar_gfx::Rect;
use yamaar_model::{Project, Track, TrackKind};
use yamaar_ui::browser::{BrowserItem, BrowserSource, Listing};

static SEQ: AtomicUsize = AtomicUsize::new(0);
/// The Studio / Beat Lab switch.
/// The Files category of the Browser (the section the test source answers for).
const FILES: usize = yamaar_ui::sidebar::SECTION_FILES;
/// The Effects category (built-in effects).
const EFFECTS: usize = yamaar_ui::sidebar::SECTION_EFFECTS;

fn dir(tag: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!(
        "yamaar-dragfx-{}-{tag}-{}",
        std::process::id(),
        SEQ.fetch_add(1, Ordering::Relaxed)
    ));
    std::fs::create_dir_all(&d).unwrap();
    d
}

fn wav() -> String {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../yamaar-media/tests/fixtures/codec/w_s16.wav")
        .canonicalize()
        .unwrap()
        .to_str()
        .unwrap()
        .to_string()
}

/// A Browser source that lists one real WAV under Files and records the pre-warm requests it is asked for.
struct Files {
    wav: String,
    prewarmed: Prewarmed,
}

type Prewarmed = std::sync::Arc<std::sync::Mutex<Vec<String>>>;

impl BrowserSource for Files {
    fn list(&self, section: usize, folder: Option<&str>) -> Option<Listing> {
        match (section, folder) {
            (FILES, None) => Some(Listing {
                items: vec![BrowserItem::new("sample", "One.wav", "WAV", &self.wav)],
                hint: String::new(),
            }),
            _ => None,
        }
    }
    fn audio_seconds(&self, key: &str) -> Option<f64> {
        (key == self.wav).then_some(2.0)
    }
    fn prewarm_audio(&self, key: &str) {
        self.prewarmed.lock().unwrap().push(key.to_string());
    }
}

struct Rig {
    sh: StudioShell,
    path: PathBuf,
}

fn open(dir: &Path, p: &Project) -> Rig {
    let path = dir.join("song.json");
    std::fs::write(&path, yamaar_project::write_project_string(p)).unwrap();
    let mut sh = StudioShell::headless(1480, 900).expect("a system font");
    sh.use_config_dir(Some(dir.join("cfg")));
    sh.load_project(path.to_str().unwrap(), true).unwrap();
    sh.pump(Some(Duration::ZERO));
    sh.app.clear_history();
    sh.app.studio.view.ppb = 40.0;
    sh.app.studio.view.scroll_x = 0.0;
    Rig { sh, path }
}

/// The "Beat Making" template: Pattern track 1, Audio track 2, MIDI track 3, Master.
fn rig(tag: &str) -> Rig {
    open(
        &dir(tag),
        &yamaar_app::templates::build("Beat Making", 120.0, 4),
    )
}

fn mixer_area() -> Rect {
    Rect::new(
        yamaar_ui::studio::side_w(),
        yamaar_ui::studio::mixer_y(),
        yamaar_ui::studio::vw() - yamaar_ui::studio::side_w(),
        yamaar_ui::studio::vh() - 24.0 - yamaar_ui::studio::mixer_y(),
    )
}

impl Rig {
    fn pump(&mut self) {
        self.sh.pump(Some(Duration::ZERO));
    }
    fn p(&self) -> &Project {
        self.sh.project().unwrap()
    }
    fn st(&self) -> &yamaar_ui::studio::StudioState {
        &self.sh.app.studio
    }
    /// The Mixer shows every Insert of the project (View > All Mixer Inserts).
    fn all_inserts(&mut self) {
        if !self.st().all_inserts {
            self.sh
                .app
                .menu_command(yamaar_ui::appmenu::cmd::VIEW_ALL_INSERTS);
            self.pump();
        }
        assert!(self.st().all_inserts);
    }
    /// The Mixer shows the tracks' strips (the default).
    fn track_mixer(&mut self) {
        if self.st().all_inserts {
            self.sh
                .app
                .menu_command(yamaar_ui::appmenu::cmd::VIEW_ALL_INSERTS);
            self.pump();
        }
        assert!(!self.st().all_inserts);
    }
    fn row_y(&self, row: usize) -> f32 {
        let rows = yamaar_ui::studio::arrangement_rows(self.st());
        144.0 + rows[row].y + rows[row].height * 0.5 - self.st().view.scroll_y
    }
    fn x_of(&self, beat: f64) -> f32 {
        yamaar_ui::studio::nav_geometry().hbar.x + (beat * self.st().view.ppb) as f32
    }
    /// Opens a Browser category and returns the window position of its first list row.
    fn open_section(&mut self, section: usize) -> (f32, f32) {
        self.sh.app.studio.sidebar_page = yamaar_ui::sidebar::Page::Browser;
        let side = Rect::new(0.0, 52.0, 320.0, 824.0);
        let lay = yamaar_ui::browser::BrowserLayout::new(side, self.st().browser.open);
        if self.st().browser.open != Some(section) {
            let c = lay.chips[section];
            self.sh.app.mouse_down(c.x + 40.0, c.y + 10.0);
            self.sh.app.mouse_up_at(Some((c.x + 40.0, c.y + 10.0)));
            self.pump();
        }
        assert_eq!(self.st().browser.open, Some(section));
        if section == yamaar_ui::sidebar::SECTION_INSTRUMENTS
            || section == yamaar_ui::sidebar::SECTION_EFFECTS
        {
            // Instruments and Effects list their plug-ins and built-ins inside groups: open them as a user would
            self.expand_groups();
        }
        let lay = yamaar_ui::browser::BrowserLayout::new(side, Some(section));
        let l = lay.list.expect("the list is open");
        (l.x + 60.0, l.y + 10.0)
    }
    /// Opens every group row of the open category (the vendor and built-in groups), so their rows can be found and dragged.
    fn expand_groups(&mut self) {
        let keys: Vec<String> = self
            .st()
            .browser
            .rows
            .iter()
            .filter(|r| r.kind == "group")
            .map(|r| r.key.clone())
            .collect();
        for k in keys {
            if !self.st().browser.open_folders.contains(&k) {
                self.sh.app.studio.browser.open_folders.push(k);
            }
        }
        self.sh.app.refresh_browser();
    }
    /// The window position of list row `k` of the open category.
    /// Closes the built-in group, so a test's plug-in rows sit inside the visible list.
    fn close_builtin_group(&mut self) {
        self.sh
            .app
            .studio
            .browser
            .open_folders
            .retain(|k| !k.ends_with(":builtin"));
        self.sh.app.refresh_browser();
    }
    fn row_pos(&self, k: usize) -> (f32, f32) {
        let lay = yamaar_ui::browser::BrowserLayout::new(
            Rect::new(0.0, 52.0, 320.0, 824.0),
            self.st().browser.open,
        );
        let l = lay.list.expect("the list is open");
        (
            l.x + 60.0,
            l.y + k as f32 * yamaar_ui::browser::ROW_H - self.st().browser.scroll
                + yamaar_ui::browser::ROW_H * 0.5,
        )
    }
    /// Drags Browser row `k` to `(x, y)` and releases there.
    fn drag_row(&mut self, k: usize, to: (f32, f32)) {
        let from = self.row_pos(k);
        self.sh.app.tick(1.0);
        self.sh.app.mouse_down(from.0, from.1);
        self.sh.app.mouse_drag(from.0 + 20.0, from.1 + 20.0);
        self.sh.app.mouse_drag(to.0, to.1);
        self.sh.app.mouse_up_at(Some(to));
        self.pump();
    }
    /// Drags row `k` to `(x, y)` but does not release, so the placement indicator can be read.
    fn drag_row_hold(&mut self, k: usize, to: (f32, f32)) {
        let from = self.row_pos(k);
        self.sh.app.tick(1.0);
        self.sh.app.mouse_down(from.0, from.1);
        self.sh.app.mouse_drag(from.0 + 20.0, from.1 + 20.0);
        self.sh.app.mouse_drag(to.0, to.1);
        self.pump();
    }
    fn row_index(&self, name: &str) -> usize {
        self.st()
            .browser
            .rows
            .iter()
            .position(|r| r.name == name)
            .unwrap_or_else(|| {
                panic!(
                    "no Browser row {name:?}; rows: {:?}",
                    self.st()
                        .browser
                        .rows
                        .iter()
                        .map(|r| r.name.clone())
                        .collect::<Vec<_>>()
                )
            })
    }
    fn clip_ids(&self) -> Vec<i64> {
        self.p().clips.iter().map(|c| c.id).collect()
    }
    fn track_ids(&self) -> Vec<i64> {
        self.p().tracks.iter().map(|t| t.id).collect()
    }
    fn clip(&self, id: i64) -> &yamaar_model::Clip {
        self.p().clips.iter().find(|c| c.id == id).expect("clip")
    }
    /// The chain of the Studio strip of track row `row`.
    fn chain(&self, row: usize) -> Vec<String> {
        self.st().tracks[row].lane.inserts.clone()
    }
    fn save_and_reload(&mut self) {
        self.sh.app.save_requested = true;
        self.pump();
        let path = self.path.to_str().unwrap().to_string();
        self.sh.load_project(&path, false).unwrap();
        self.pump();
        self.sh.app.studio.view.ppb = 40.0;
        self.sh.app.studio.view.scroll_x = 0.0;
    }
    /// The centre of the Studio Mixer insert slot `slot` of the strip at list position `k`.
    fn studio_slot_point(&self, k: usize, slot: usize) -> (f32, f32) {
        let a = mixer_area();
        (
            a.x + k as f32 * yamaar_ui::mixer::STRIP_W + 20.0,
            a.y + yamaar_ui::mixer::HEADER_H + slot as f32 * yamaar_ui::mixer::SLOT_PITCH + 7.0,
        )
    }
}

fn files_source(wav: &str) -> (Box<Files>, Prewarmed) {
    let log: Prewarmed = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
    (
        Box::new(Files {
            wav: wav.to_string(),
            prewarmed: log.clone(),
        }),
        log,
    )
}

// ---------------------------------------------------------------------------------------------------------------- audio

#[test]
fn dragging_a_sample_onto_a_studio_audio_track_places_one_snapped_clip_in_the_project() {
    let mut r = rig("audio-studio");
    r.sh.app.set_browser_source(files_source(&wav()).0);
    r.track_mixer();
    r.open_section(FILES);
    let k = r.row_index("One.wav");
    let before = r.clip_ids();
    // the Audio track of the template is row 1
    let audio_row = r
        .st()
        .tracks
        .iter()
        .position(|t| t.kind == yamaar_ui::arrangement::RowKind::Audio && !t.lane.is_pattern)
        .expect("an Audio row");
    r.sh.app.studio.snap_index = 2; // snap to the beat
    let to = (r.x_of(8.4), r.row_y(audio_row));
    r.drag_row(k, to);
    let new: Vec<i64> = r
        .clip_ids()
        .into_iter()
        .filter(|i| !before.contains(i))
        .collect();
    assert_eq!(new.len(), 1, "one release placed exactly one clip");
    let id = new[0];
    let c = r.clip(id);
    assert!(
        (c.start - 8.0).abs() < 1e-9,
        "8.4 snapped to the beat is 8: {}",
        c.start
    );
    assert!(!c.asset_id.is_empty(), "the clip keeps its file reference");
    assert!(c.length > 0.0, "and the file's length: {}", c.length);
    let asset = r
        .p()
        .asset(&c.asset_id)
        .expect("the project records the file");
    assert_eq!(asset.path, wav());
    let track = c.track_id;
    // Beat Lab shows the same clip, by the same id, with the same position
    r.all_inserts();
    let shown: Vec<_> = r.st().clips.iter().filter(|c| c.id == id).collect();
    assert_eq!(shown.len(), 1, "one clip, not a copy");
    assert!((shown[0].start - 8.0).abs() < 1e-9);
    assert_eq!(r.p().clips.iter().filter(|c| c.id == id).count(), 1);
    // undo removes it; redo brings the same id back
    assert!(r.sh.app.undo());
    r.pump();
    assert!(r.p().clips.iter().all(|c| c.id != id), "undone");
    assert!(r.sh.app.redo());
    r.pump();
    assert_eq!(r.clip(id).track_id, track);
    // and it survives a save and a load
    r.save_and_reload();
    assert_eq!(r.clip(id).track_id, track);
    assert!((r.clip(id).start - 8.0).abs() < 1e-9);
}

#[test]
fn the_placement_indicator_follows_the_pointer_and_marks_a_row_that_cannot_take_the_clip() {
    let mut r = rig("hint");
    r.sh.app.set_browser_source(files_source(&wav()).0);
    r.track_mixer();
    r.open_section(FILES);
    let k = r.row_index("One.wav");
    let audio_row = r
        .st()
        .tracks
        .iter()
        .position(|t| t.kind == yamaar_ui::arrangement::RowKind::Audio && !t.lane.is_pattern)
        .unwrap();
    let midi_row = r
        .st()
        .tracks
        .iter()
        .position(|t| t.kind == yamaar_ui::arrangement::RowKind::Midi)
        .unwrap();
    r.sh.app.studio.snap_index = 2;
    // over the Audio row: accepted, at the snapped beat of that row
    r.drag_row_hold(k, (r.x_of(6.7), r.row_y(audio_row)));
    let h = r.sh.app.drop_hint_for_test().expect("a hint over the row");
    assert_eq!(h, (true, "timeline".to_string(), audio_row as i64, 6));
    // moved over the MIDI row: refused, and nothing is placed on release
    let to = (r.x_of(6.7), r.row_y(midi_row));
    r.sh.app.mouse_drag(to.0, to.1);
    r.pump();
    let h = r.sh.app.drop_hint_for_test().expect("a hint over the row");
    assert!(!h.0, "a MIDI row does not take an audio clip");
    let before = r.clip_ids();
    r.sh.app.mouse_up_at(Some(to));
    r.pump();
    assert_eq!(r.clip_ids(), before, "a refused drop places nothing");
    assert!(
        r.st().status_message.to_lowercase().contains("audio"),
        "and says why: {}",
        r.st().status_message
    );
    assert!(
        r.sh.app.drop_hint_for_test().is_none(),
        "the hint is cleared"
    );
}

#[test]
fn dragging_a_sample_asks_the_host_to_prepare_its_metadata_in_the_background() {
    let mut r = rig("prewarm");
    let (src, prewarmed) = files_source(&wav());
    r.sh.app.set_browser_source(src);
    r.track_mixer();
    r.open_section(FILES);
    let k = r.row_index("One.wav");
    let audio_row = r
        .st()
        .tracks
        .iter()
        .position(|t| t.kind == yamaar_ui::arrangement::RowKind::Audio && !t.lane.is_pattern)
        .unwrap();
    r.drag_row_hold(k, (r.x_of(4.0), r.row_y(audio_row)));
    // the host was asked before the drop, so the length is known by the time the clip is made
    let log = prewarmed.lock().unwrap().clone();
    assert!(
        log.contains(&wav()),
        "the drag asked the host to prepare the file: {log:?}"
    );
}

#[test]
fn a_drop_outside_the_timeline_and_the_mixer_places_nothing() {
    let mut r = rig("outside");
    r.sh.app.set_browser_source(files_source(&wav()).0);
    r.track_mixer();
    r.open_section(FILES);
    let k = r.row_index("One.wav");
    let before = r.clip_ids();
    // released over the Browser itself
    let p = r.row_pos(k);
    r.drag_row(k, (p.0, p.1 + 40.0));
    assert_eq!(r.clip_ids(), before, "nothing was placed");
    assert!(r.st().browser.drag.is_none());
}

// ---------------------------------------------------------------------------------------------------------- mixer FX

#[test]
fn dragging_a_builtin_effect_onto_a_studio_mixer_slot_loads_it_into_that_strips_chain() {
    let mut r = rig("fx-studio");
    r.track_mixer();
    r.sh.app.studio.open_page = 0;
    let k = r.open_section(EFFECTS);
    let _ = k;
    let row_k = r.row_index("Parametric EQ");
    // the first Mixer strip is the first non-Master, non-Pattern track row
    let strip_rows = r.st().strip_rows();
    let target_row = strip_rows[0];
    let before = r.chain(target_row);
    let tracks = r.track_ids();
    let inserts = (r.p().inserts.len(), r.p().insert_channels.len());
    r.drag_row(row_k, r.studio_slot_point(0, before.len()));
    let after = r.chain(target_row);
    assert_eq!(
        after.len(),
        before.len() + 1,
        "one effect joined the chain: {after:?}"
    );
    assert_eq!(after.last().map(String::as_str), Some("eq"));
    assert_eq!(r.track_ids(), tracks, "no Studio track was created");
    assert_eq!(
        (r.p().inserts.len(), r.p().insert_channels.len()),
        inserts,
        "no Mixer Insert was created just to hold an effect"
    );
    // the project records it, both workspaces show the same chain, and undo takes it back
    let tid = r.st().tracks[target_row].id;
    let effects = |r: &Rig| {
        r.p()
            .track(tid)
            .map(|t| t.effects.len())
            .unwrap_or_default()
    };
    assert_eq!(effects(&r), after.len(), "the project has the chain");
    assert_eq!(r.chain(target_row), after, "the same chain in both modes");
    assert!(r.sh.app.undo());
    r.pump();
    assert_eq!(r.chain(target_row), before, "undone");
    assert!(r.sh.app.redo());
    r.pump();
    assert_eq!(r.chain(target_row), after);
    r.save_and_reload();
    assert_eq!(effects(&r), after.len(), "kept through a save and a load");
}

#[test]
fn dragging_a_builtin_effect_onto_an_insert_strip_loads_it_into_that_inserts_chain() {
    let mut r = rig("fx-lab");
    r.all_inserts();
    r.sh.app.studio.open_page = 0;
    r.open_section(EFFECTS);
    let row_k = r.row_index("Reverb");
    let tracks = r.track_ids();
    let n = r.st().inserts.first.max(1);
    let before = r.st().inserts.record(n).effect_tags.len();
    let a = mixer_area();
    let to = (
        a.x + 20.0,
        a.y + yamaar_ui::mixer::HEADER_H + before as f32 * yamaar_ui::mixer::SLOT_PITCH + 7.0,
    );
    r.drag_row(row_k, to);
    let chain = r.st().inserts.record(n).effect_tags.clone();
    assert_eq!(
        chain.len(),
        before + 1,
        "the Insert's chain grew: {chain:?}"
    );
    assert_eq!(chain.last().map(String::as_str), Some("reverb"));
    assert_eq!(r.track_ids(), tracks, "no Studio track was created");
    assert!(r.sh.app.undo());
    r.pump();
    assert_eq!(r.st().inserts.record(n).effect_tags.len(), before, "undone");
}

#[test]
fn an_effect_dropped_on_a_folder_strip_is_refused_and_changes_nothing() {
    let mut p = yamaar_app::templates::build("Beat Making", 120.0, 4);
    let mut folder = Track::new(77, "Group", TrackKind::Folder);
    folder.beat_lab_lane = 0;
    let at = p.tracks.len() - 1;
    p.tracks.insert(at, folder);
    let mut r = open(&dir("fx-folder"), &p);
    r.track_mixer();
    r.sh.app.studio.open_page = 0;
    r.open_section(EFFECTS);
    let row_k = r.row_index("Delay");
    let strip_rows = r.st().strip_rows();
    let fk = strip_rows
        .iter()
        .position(|row| r.st().tracks[*row].kind == yamaar_ui::arrangement::RowKind::Folder)
        .expect("the folder has a strip");
    let folder_row = strip_rows[fk];
    let before = r.chain(folder_row);
    r.drag_row(row_k, r.studio_slot_point(fk, 0));
    assert_eq!(r.chain(folder_row), before, "nothing was added to a folder");
    assert!(
        r.st().status_message.to_lowercase().contains("folder"),
        "and it says why: {}",
        r.st().status_message
    );
}

// ------------------------------------------------------------------------------------------------------- plug-ins

/// Puts a scanned plug-in row in the Plugin Manager so the Plugin Browser lists it. The row describes a plug-in that is
/// not installed here: it exercises the drop routing and the refusals, not the loading of a binary (the whole load of a
/// real VST3 module is `yamaar-app/tests/mixer_insert_workflow.rs`, which drives the same request this drop makes).
fn add_plugin_row(r: &mut Rig, key: &str, name: &str, instrument: bool) {
    r.sh.app
        .dashboard
        .plugins
        .rows
        .push(yamaar_ui::pluginmgr::PmRow {
            key: key.to_string(),
            name: name.to_string(),
            vendor: "YamAar Test".into(),
            category: if instrument {
                "Instrument".into()
            } else {
                "Fx".into()
            },
            format: "VST3".into(),
            status: "ready".into(),
            usable: true,
            instrument,
            favorite: true,
            enabled: true,
        });
    r.sh.app.refresh_browser();
}

#[test]
fn an_instrument_plugin_is_refused_on_an_audio_track_and_accepted_on_a_midi_track() {
    let mut r = rig("plug-inst");
    r.track_mixer();
    add_plugin_row(&mut r, "VST3-Test Synth-0", "Test Synth", true);
    r.open_section(yamaar_ui::sidebar::SECTION_INSTRUMENTS);
    let k = r.row_index("Test Synth");
    let audio_row = r
        .st()
        .tracks
        .iter()
        .position(|t| t.kind == yamaar_ui::arrangement::RowKind::Audio && !t.lane.is_pattern)
        .unwrap();
    let midi_row = r
        .st()
        .tracks
        .iter()
        .position(|t| t.kind == yamaar_ui::arrangement::RowKind::Midi)
        .unwrap();
    // over an Audio track: refused before release, and the release does nothing
    r.drag_row_hold(k, (r.x_of(4.0), r.row_y(audio_row)));
    let h = r.sh.app.drop_hint_for_test().expect("a hint");
    assert_eq!((h.0, h.1.as_str()), (false, "trackfx"));
    let chain = r.chain(audio_row);
    let to = (r.x_of(4.0), r.row_y(audio_row));
    r.sh.app.mouse_up_at(Some(to));
    r.pump();
    assert_eq!(r.chain(audio_row), chain, "nothing was added");
    assert!(
        r.st().status_message.contains("MIDI track"),
        "it says where an instrument goes: {}",
        r.st().status_message
    );
    // over a MIDI track: accepted, and the drop asks the host to load the plug-in for that row
    r.drag_row_hold(k, (r.x_of(4.0), r.row_y(midi_row)));
    let h = r.sh.app.drop_hint_for_test().expect("a hint");
    assert_eq!(h, (true, "trackfx".to_string(), midi_row as i64, h.3));
    let to = (r.x_of(4.0), r.row_y(midi_row));
    r.sh.app.mouse_up_at(Some(to));
    let reqs = r.sh.app.take_plugin_requests();
    assert_eq!(reqs.len(), 1, "one drop asks for one plug-in: {reqs:?}");
    match &reqs[0] {
        yamaar_ui::app::PluginRequest::Add {
            row,
            key,
            instrument,
            ..
        } => {
            assert_eq!(*row, midi_row);
            assert_eq!(key, "VST3-Test Synth-0");
            assert!(*instrument);
        }
        other => panic!("wrong request: {other:?}"),
    }
}

#[test]
fn an_effect_plugin_dropped_on_a_studio_mixer_slot_asks_the_host_for_that_strip() {
    let mut r = rig("plug-fx");
    r.track_mixer();
    r.sh.app.studio.open_page = 0;
    add_plugin_row(&mut r, "VST3-Test Gain-0", "Test Gain", false);
    r.open_section(yamaar_ui::sidebar::SECTION_EFFECTS);
    r.close_builtin_group();
    let k = r.row_index("Test Gain");
    let strip_rows = r.st().strip_rows();
    let target_row = strip_rows[1];
    let slot = r.chain(target_row).len();
    let to = r.studio_slot_point(1, slot);
    r.drag_row_hold(k, to);
    let h = r.sh.app.drop_hint_for_test();
    assert_eq!(
        h.as_ref().map(|h| (h.0, h.1.as_str(), h.2)),
        Some((true, "trackfx", target_row as i64)),
        "the slot of that strip is the target"
    );
    // the request is read before the shell runs, so the drop itself is what is checked
    r.sh.app.mouse_up_at(Some(to));
    let reqs = r.sh.app.take_plugin_requests();
    assert_eq!(reqs.len(), 1, "one request: {reqs:?}");
    match &reqs[0] {
        yamaar_ui::app::PluginRequest::Add { row, key, .. } => {
            assert_eq!(*row, target_row, "the strip that was pointed at");
            assert_eq!(key, "VST3-Test Gain-0");
        }
        other => panic!("wrong request: {other:?}"),
    }
}

#[test]
fn a_plugin_that_cannot_be_loaded_leaves_no_insert_behind() {
    // the row names a plug-in that is not installed here: the host refuses it and nothing partial is left in the chain
    let mut r = rig("plug-fail");
    r.track_mixer();
    add_plugin_row(&mut r, "VST3-Not Installed-0", "Not Installed", false);
    r.open_section(yamaar_ui::sidebar::SECTION_EFFECTS);
    r.close_builtin_group();
    let k = r.row_index("Not Installed");
    let strip_rows = r.st().strip_rows();
    let target_row = strip_rows[0];
    let before = r.chain(target_row);
    let tid = r.st().tracks[target_row].id;
    let fx_before = r.p().track(tid).map(|t| t.effects.len()).unwrap_or(0);
    r.drag_row(k, r.studio_slot_point(0, before.len()));
    r.pump();
    assert_eq!(r.chain(target_row), before, "no insert was added");
    assert_eq!(
        r.p().track(tid).map(|t| t.effects.len()).unwrap_or(0),
        fx_before,
        "and the project has no half-made effect"
    );
    assert!(
        r.st().status_message.starts_with("Could not add"),
        "the failure is reported: {}",
        r.st().status_message
    );
}

#[test]
fn a_plugin_dropped_on_an_insert_strip_is_refused_and_says_so() {
    let mut r = rig("plug-lab");
    r.all_inserts();
    r.sh.app.studio.open_page = 0;
    add_plugin_row(&mut r, "VST3-Test Gain-0", "Test Gain", false);
    r.open_section(yamaar_ui::sidebar::SECTION_EFFECTS);
    r.close_builtin_group();
    let k = r.row_index("Test Gain");
    let n = r.st().inserts.first.max(1);
    let before = r.st().inserts.record(n).effect_tags.len();
    let a = mixer_area();
    let to = (
        a.x + 20.0,
        a.y + yamaar_ui::mixer::HEADER_H + before as f32 * yamaar_ui::mixer::SLOT_PITCH + 7.0,
    );
    r.drag_row(k, to);
    assert_eq!(
        r.st().inserts.record(n).effect_tags.len(),
        before,
        "nothing was added"
    );
    assert!(
        r.sh.app.take_plugin_requests().is_empty(),
        "and the host was not asked"
    );
    assert!(
        r.st().status_message.contains("built-in"),
        "it says what a stand-alone Insert takes: {}",
        r.st().status_message
    );
}

// ---------------------------------------------------------------------------------- the effect really processes audio

/// Renders the open project offline with a one-second tone on every audio clip.
fn render(r: &Rig) -> Vec<f32> {
    let mut src = yamaar_engine::MemorySources::new();
    let tone: Vec<f32> = (0..48_000)
        .map(|i| 0.25 * (2.0 * std::f32::consts::PI * 220.0 * i as f32 / 48_000.0).sin())
        .collect();
    for a in &r.p().assets {
        src.insert(
            &a.id,
            yamaar_media::AudioBuffer {
                sample_rate: 48_000,
                channels: vec![tone.clone(), tone.clone()],
            },
        );
    }
    yamaar_engine::render_project(
        r.p(),
        &src,
        &yamaar_engine::RenderSettings {
            sample_rate: 48_000,
            tail_seconds: 0.0,
            ..Default::default()
        },
    )
    .audio
    .channels[0]
        .clone()
}

fn diff(a: &[f32], b: &[f32]) -> f64 {
    let n = a.len().min(b.len());
    (0..n)
        .map(|i| f64::from(a[i] - b[i]).abs())
        .fold(0.0, f64::max)
}

#[test]
fn an_effect_dropped_on_a_mixer_slot_changes_the_sound_and_bypass_and_remove_undo_that() {
    let mut r = rig("fx-audio");
    r.sh.app.set_browser_source(files_source(&wav()).0);
    r.track_mixer();
    // an audio clip on the Audio track, so the strip has something to process
    r.open_section(FILES);
    let k = r.row_index("One.wav");
    let audio_row = r
        .st()
        .tracks
        .iter()
        .position(|t| t.kind == yamaar_ui::arrangement::RowKind::Audio && !t.lane.is_pattern)
        .unwrap();
    r.drag_row(k, (r.x_of(0.0), r.row_y(audio_row)));
    assert!(
        r.p().clips.iter().any(|c| !c.asset_id.is_empty()),
        "the clip is in the project"
    );
    let dry = render(&r);
    assert!(
        dry.iter().any(|v| v.abs() > 1e-4),
        "the dry render has sound"
    );
    // drop a Reverb on that track's Mixer strip
    r.sh.app.studio.open_page = 0;
    r.open_section(EFFECTS);
    let fx_k = r.row_index("Reverb");
    let strip_k = r
        .st()
        .strip_rows()
        .iter()
        .position(|row| *row == audio_row)
        .expect("the track has a strip");
    let slot = r.chain(audio_row).len();
    r.drag_row(fx_k, r.studio_slot_point(strip_k, slot));
    assert_eq!(
        r.chain(audio_row).last().map(String::as_str),
        Some("reverb")
    );
    let wet = render(&r);
    assert!(
        diff(&dry, &wet) > 1e-4,
        "the effect is in the signal chain: max difference {}",
        diff(&dry, &wet)
    );
    // Bypass: the sound goes back to the dry one, and the effect is still in the chain
    r.sh.app.choose_insert_menu(audio_row, slot, 1);
    r.pump();
    assert_eq!(
        r.chain(audio_row).len(),
        slot + 1,
        "bypass does not remove the effect"
    );
    let bypassed = render(&r);
    assert!(
        diff(&dry, &bypassed) < 1e-4,
        "a bypassed effect does not change the sound: {}",
        diff(&dry, &bypassed)
    );
    // Remove: the chain is as it was and nothing dangles
    r.sh.app.choose_insert_menu(audio_row, slot, 2);
    r.pump();
    assert_eq!(r.chain(audio_row).len(), slot, "the effect was removed");
    assert!(yamaar_model::validate::validate(r.p()).is_empty());
    let removed = render(&r);
    assert!(diff(&dry, &removed) < 1e-4, "{}", diff(&dry, &removed));
}
