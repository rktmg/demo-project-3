use std::time::{Duration, Instant};
use yamaar_app::project_view::{sample_project, studio_from_project, EngineBridge};
use yamaar_ui::app::TransportRequest;
use yamaar_ui::arrangement::RowKind;

#[test]
fn project_maps_to_studio_state() {
    let p = sample_project();
    let st = studio_from_project(&p);
    assert_eq!(st.tracks.len(), 3);
    assert_eq!(st.tracks[0].header.name, "Lead");
    assert_eq!(st.tracks[0].kind, RowKind::Midi);
    assert_eq!(st.tracks.last().unwrap().kind, RowKind::Master);
    assert_eq!(st.clips.len(), 2);
    assert_eq!(st.clips[0].notes.len(), 8);
    assert_eq!(st.header.bpm, "110.00");
    assert_eq!(st.project_name, "Sample Song");
    assert!(st.view.extent_beats >= 24.0);
}

#[test]
fn project_survives_save_and_load() {
    let p = sample_project();
    let text = yamaar_project::write_project_string(&p);
    let q = yamaar_project::read_project_str(&text).unwrap();
    assert_eq!(studio_from_project(&q).clips.len(), 2);
}

/// Uses ALSA's `null` device (needs no hardware); skipped where there is no back-end. That device does not pace itself: an
/// optimised build renders the whole sample song within a few polls and the transport stops at its end, so the test polls
/// fast and takes the playhead's advance (which only a playing engine produces) as the evidence, not one sighting of
/// `Playing`.
#[test]
fn engine_plays_and_stops() {
    let p = sample_project();
    let Ok(mut e) = EngineBridge::open(&p, std::path::Path::new("."), 48000, Some("null")) else {
        eprintln!("no audio back-end: skipped");
        return;
    };
    e.send(TransportRequest::Play);
    let t0 = Instant::now();
    let mut max_beats = 0.0f64;
    let mut saw_playing = false;
    while t0.elapsed() < Duration::from_millis(1500) {
        let (b, playing) = e.poll();
        saw_playing |= playing;
        max_beats = max_beats.max(b);
        std::thread::sleep(Duration::from_millis(1));
    }
    assert!(
        saw_playing || max_beats > 0.5,
        "transport never played: {max_beats} beats"
    );
    assert!(max_beats > 0.5, "playhead did not advance: {max_beats}");
    e.send(TransportRequest::Stop);
    std::thread::sleep(Duration::from_millis(200));
    assert!(!e.poll().1);
}

#[test]
fn ui_edits_flow_into_the_project_and_change_the_render() {
    use yamaar_app::project_view::apply_ui_to_project;
    use yamaar_engine::{render_project, MemorySources, RenderSettings};
    let mut p = sample_project();
    let mut st = studio_from_project(&p);
    assert!(!apply_ui_to_project(&st, &mut p), "no edit yet");
    let rms = |p: &yamaar_model::Project| {
        let r = render_project(
            p,
            &MemorySources::new(),
            &RenderSettings {
                sample_rate: 48000,
                tail_seconds: 0.5,
                ..Default::default()
            },
        );
        let (l, rt) = (&r.audio.channels[0], &r.audio.channels[1]);
        (l.iter()
            .chain(rt.iter())
            .map(|v| (*v as f64).powi(2))
            .sum::<f64>()
            / (l.len() + rt.len()) as f64)
            .sqrt()
    };
    let loud = rms(&p);
    assert!(loud > 1e-4, "sample project is audible: {loud}");
    st.tracks[0].header.mute = true;
    assert!(apply_ui_to_project(&st, &mut p));
    assert!(p.tracks[0].mute);
    let quieter = rms(&p);
    assert!(
        quieter < loud * 0.9,
        "muting the lead lowers the level ({quieter} vs {loud})"
    );
    st.tracks[1].header.mute = true;
    apply_ui_to_project(&st, &mut p);
    assert!(rms(&p) < 1e-6, "both tracks muted = silence");
}

#[test]
fn hot_swapping_the_renderer_keeps_the_engine_running() {
    use yamaar_app::project_view::apply_ui_to_project;
    let mut p = sample_project();
    let Ok(mut e) = EngineBridge::open(&p, std::path::Path::new("."), 48000, Some("null")) else {
        return;
    };
    // the null device may run faster than real time, so loop to keep the transport alive
    e.send(TransportRequest::Loop {
        on: true,
        start: 0.0,
        end: 4.0,
    });
    e.send(TransportRequest::Play);
    let mut st = studio_from_project(&p);
    std::thread::sleep(Duration::from_millis(300));
    st.tracks[0].header.solo = true;
    assert!(apply_ui_to_project(&st, &mut p));
    e.update_project(&p);
    let mut moved = false;
    let mut last = e.poll().0;
    let t0 = Instant::now();
    while t0.elapsed() < Duration::from_millis(600) {
        std::thread::sleep(Duration::from_millis(15));
        let (b, playing) = e.poll();
        assert!(playing, "engine stopped after the swap");
        moved |= (b - last).abs() > 1e-6;
        last = b;
    }
    assert!(moved, "playhead froze after the swap");
    assert!(last <= 4.01, "loop still applies after the swap: {last}");
}

#[test]
fn save_writes_ui_edits_back_to_the_project_file() {
    use yamaar_app::gui::studio_shell::StudioShell;
    use yamaar_ui::app::AppKey;
    let Some(mut sh) = StudioShell::headless(1480, 900) else {
        return;
    };
    let path = std::env::temp_dir().join(format!("yamaar_save_test_{}.json", std::process::id()));
    std::fs::write(
        &path,
        yamaar_project::write_project_string(&sample_project()),
    )
    .unwrap();
    sh.load_project(path.to_str().unwrap(), false).unwrap();
    // mute the first strip through the Mixer, then Save
    let (strips, _) = yamaar_ui::studio::mixer_strips(&sh.app.studio);
    let g = yamaar_ui::mixer::strip_geometry(yamaar_ui::mixer::STRIP_W, 290.0, &strips[0]);
    assert!(sh
        .app
        .mouse_down(325.0 + g.mute.x + 3.0, 586.0 + g.mute.y + 3.0));
    sh.app.mouse_up();
    sh.app.key(AppKey::Save);
    sh.pump(None);
    let saved = yamaar_project::read_project_bytes(&std::fs::read(&path).unwrap()).unwrap();
    assert!(
        saved.tracks[0].mute,
        "the mute made in the UI is in the saved file"
    );
    assert_eq!(saved.name, "Sample Song");
    assert!(!sh.app.studio.header.unsaved, "saved");
    let _ = std::fs::remove_file(path);
}

#[test]
fn clip_moves_and_deletes_reach_the_project() {
    use yamaar_app::project_view::apply_ui_to_project;
    let mut p = sample_project();
    let mut st = studio_from_project(&p);
    st.clips[0].start = 2.0;
    assert!(apply_ui_to_project(&st, &mut p));
    assert_eq!(p.clips.iter().find(|c| c.id == 1).unwrap().start, 2.0);
    st.clips[1].row = 0; // Bassline dragged onto the Lead track
    apply_ui_to_project(&st, &mut p);
    assert_eq!(p.clips.iter().find(|c| c.id == 2).unwrap().track_id, 1);
    st.clips.remove(0);
    assert!(apply_ui_to_project(&st, &mut p));
    assert_eq!(p.clips.len(), 1);
}

#[test]
fn split_and_duplicate_create_project_clips_with_trimmed_notes() {
    use yamaar_app::project_view::apply_ui_to_project;
    use yamaar_ui::app::{AppKey, StudioApp};
    let mut p = sample_project();
    let mut app = StudioApp::new();
    app.studio = studio_from_project(&p);
    app.studio.clips[0].selected = true; // Melody: 8 notes of 1 beat, clip 0..8
    app.studio.view.playhead_beats = 3.5;
    assert!(app.key(AppKey::Split));
    assert!(apply_ui_to_project(&app.studio, &mut p));
    assert_eq!(p.clips.len(), 3);
    let left = p.clips.iter().find(|c| c.id == 1).unwrap();
    let right = p.clips.iter().find(|c| c.id != 1 && c.id != 2).unwrap();
    assert_eq!(left.length, 3.5);
    assert_eq!(left.notes.len(), 4, "notes starting before the cut stay");
    assert!(
        left.notes.iter().all(|n| n.start + n.length <= 3.5 + 1e-9),
        "and are trimmed to the cut"
    );
    assert_eq!((right.start, right.length), (3.5, 4.5));
    assert_eq!(right.notes.len(), 4);
    assert!(
        (right.notes[0].start - 0.5).abs() < 1e-9,
        "later notes are re-based on the new clip start"
    );
    app.studio.clips.iter_mut().for_each(|c| c.selected = false);
    app.studio.clips[1].selected = true;
    assert!(app.key(AppKey::Duplicate));
    apply_ui_to_project(&app.studio, &mut p);
    assert_eq!(p.clips.len(), 4);
}

#[test]
fn controller_events_follow_their_clip_through_the_arrangement_and_a_split() {
    use yamaar_app::project_view::apply_ui_to_project;
    use yamaar_model::{control_kind, ControlEvent};
    use yamaar_ui::app::{AppKey, StudioApp};
    let mut p = sample_project();
    let event = |id, beat, value| ControlEvent {
        id,
        kind: control_kind::CC,
        number: 1,
        beat,
        value,
        raw: yamaar_core::Obj::new(),
    };
    p.clips.iter_mut().find(|c| c.id == 1).unwrap().controls =
        vec![event(900, 1.0, 10), event(901, 5.0, 50)].into();
    let mut app = StudioApp::new();
    app.studio = studio_from_project(&p);
    // nothing changes when the arrangement is written back untouched
    assert!(!apply_ui_to_project(&app.studio, &mut p));
    app.studio.clips[0].selected = true;
    app.studio.view.playhead_beats = 3.5;
    assert!(app.key(AppKey::Split));
    assert!(apply_ui_to_project(&app.studio, &mut p));
    let left = p.clips.iter().find(|c| c.id == 1).unwrap();
    let right = p.clips.iter().find(|c| c.id != 1 && c.id != 2).unwrap();
    let beats = |c: &yamaar_model::Clip| -> Vec<(f64, i64)> {
        c.controls.iter().map(|e| (e.beat, e.value)).collect()
    };
    assert_eq!(beats(left), vec![(1.0, 10)], "events before the cut stay");
    assert_eq!(
        beats(right),
        vec![(1.5, 50)],
        "later events move to the new clip, re-based on its start"
    );
}

#[test]
fn context_menu_edits_reach_the_project() {
    use yamaar_app::project_view::apply_ui_to_project;
    use yamaar_ui::app::{AppKey, StudioApp};
    let mut p = sample_project();
    let mut app = StudioApp::new();
    app.studio = studio_from_project(&p);
    let click = |a: &mut StudioApp, text: &str| {
        let e = a.menu_entries().into_iter().find(|e| e.0 == text).unwrap();
        a.mouse_down(e.2.x + 10.0, e.2.y + 12.0);
    };
    // rename clip 0 through the prompt
    let g = yamaar_ui::studio::nav_geometry();
    let rows = yamaar_ui::studio::arrangement_rows(&app.studio);
    let r = yamaar_ui::arrangement::clip_rect(
        &app.studio.view,
        &rows[app.studio.clips[0].row],
        &app.studio.clips[0],
    );
    assert!(app.context_click(g.hbar.x + r.x + 10.0, 144.0 + r.y + r.h * 0.5));
    click(&mut app, "Rename...");
    for ch in " II".chars() {
        app.text_input(ch);
    }
    app.key(AppKey::Enter);
    assert!(apply_ui_to_project(&app.studio, &mut p));
    assert!(p
        .clips
        .iter()
        .find(|c| c.id == 1)
        .unwrap()
        .name
        .ends_with(" II"));
    // a new MIDI clip appears on the project's MIDI track with the chosen length
    let ui_row = 0; // Lead (MIDI)
    let y = 144.0 + rows[ui_row].y + rows[ui_row].height * 0.5;
    let x = g.hbar.x + 30.0 * app.studio.view.ppb as f32 + 1.0; // past the sample clips, still on screen
    assert!(app.context_click(x, y));
    click(&mut app, "Add MIDI clip here");
    assert!(apply_ui_to_project(&app.studio, &mut p));
    let n = p.clips.last().unwrap();
    assert_eq!(n.kind, yamaar_model::ClipKind::Midi);
    assert_eq!(n.length, 4.0);
    assert!(n.notes.is_empty());
    assert_eq!(
        n.track_id,
        p.clips.iter().find(|c| c.id == 1).unwrap().track_id
    );
}

#[test]
fn track_menu_edits_reach_the_project() {
    use yamaar_app::project_view::apply_ui_to_project;
    use yamaar_ui::app::StudioApp;
    let mut p = sample_project();
    let mut app = StudioApp::new();
    app.studio = studio_from_project(&p);
    assert_eq!(
        app.studio.tracks.iter().map(|t| t.id).collect::<Vec<_>>(),
        [1, 2, 3]
    );
    let pick = |a: &mut StudioApp, text: &str| {
        let e = a
            .menu_entries()
            .into_iter()
            .find(|e| e.0 == text)
            .unwrap_or_else(|| panic!("no {text}"));
        assert!(a.mouse_down(e.2.x + 10.0, e.2.y + 10.0));
    };
    // rows: Lead 144..216, Bass 216..288
    // Duplicate Lead: a new project track (clone of Lead, "Lead Copy") right after it with a copy of its clip
    assert!(app.context_click(420.0, 170.0));
    pick(&mut app, "Duplicate track");
    assert!(apply_ui_to_project(&app.studio, &mut p));
    let names: Vec<_> = p.tracks.iter().map(|t| t.name.as_str()).collect();
    assert_eq!(names, ["Lead", "Lead Copy", "Bass", "Master"]);
    let copy = p.tracks.iter().find(|t| t.name == "Lead Copy").unwrap();
    assert!(copy.id > 3);
    assert_eq!(copy.kind, yamaar_model::TrackKind::Midi);
    assert_eq!(p.clips.len(), 3);
    let cc = p
        .clips
        .iter()
        .find(|c| c.track_id == copy.id)
        .expect("the copy has a clip");
    assert_eq!(cc.notes.len(), 8, "notes were cloned from the origin clip");
    assert_eq!(cc.name, "Melody");
    // Move Bass up: the project order follows
    assert!(app.context_click(420.0, 144.0 + 72.0 * 2.0 + 20.0));
    pick(&mut app, "Move up");
    apply_ui_to_project(&app.studio, &mut p);
    assert_eq!(
        p.tracks.iter().map(|t| t.name.as_str()).collect::<Vec<_>>(),
        ["Lead", "Bass", "Lead Copy", "Master"]
    );
    // Colour 3 and a new name
    assert!(app.context_click(420.0, 144.0 + 72.0 + 20.0));
    let col = app
        .menu_entries()
        .into_iter()
        .find(|e| e.0 == "Colour")
        .unwrap();
    app.mouse_move(col.2.x + 20.0, col.2.y + 10.0);
    let sub = app.submenu_entries();
    assert!(app.mouse_down(sub[2].2.x + 10.0, sub[2].2.y + 10.0));
    assert!(apply_ui_to_project(&app.studio, &mut p));
    let bass = p.tracks.iter().find(|t| t.id == 2).unwrap();
    assert_eq!(
        bass.colour,
        0xff00_0000
            | ((yamaar_ui::palette::TRACK_COLOURS[2].r as u32) << 16)
            | ((yamaar_ui::palette::TRACK_COLOURS[2].g as u32) << 8)
            | yamaar_ui::palette::TRACK_COLOURS[2].b as u32
    );
    // Delete Bass: the track is gone from the project; ADR-0004: its clip is kept, Unassigned (no track)
    let clips_before = p.clips.len();
    assert!(app.context_click(420.0, 144.0 + 72.0 + 20.0));
    pick(&mut app, "Delete track");
    assert!(apply_ui_to_project(&app.studio, &mut p));
    assert!(p.tracks.iter().all(|t| t.id != 2));
    assert_eq!(p.clips.len(), clips_before, "no clip was destroyed");
    assert!(
        p.clips.iter().filter(|c| c.track_id == -1).count() >= 1,
        "the deleted track's clip is Unassigned"
    );
    // and the round trip through the file keeps it
    let q = yamaar_project::read_project_str(&yamaar_project::write_project_string(&p)).unwrap();
    assert_eq!(
        q.tracks.iter().map(|t| t.name.as_str()).collect::<Vec<_>>(),
        ["Lead", "Lead Copy", "Master"]
    );
    assert_eq!(studio_from_project(&q).tracks.len(), 3);
}

#[test]
fn minimize_collapse_and_height_reach_the_project() {
    use yamaar_app::project_view::apply_ui_to_project;
    use yamaar_ui::app::StudioApp;
    let mut p = sample_project();
    let mut app = StudioApp::new();
    app.studio = studio_from_project(&p);
    assert!(app.context_click(420.0, 170.0));
    let e = app
        .menu_entries()
        .into_iter()
        .find(|e| e.0 == "Minimize track")
        .unwrap();
    assert!(app.mouse_down(e.2.x + 10.0, e.2.y + 10.0));
    assert!(apply_ui_to_project(&app.studio, &mut p));
    assert!(p.tracks.iter().find(|t| t.id == 1).unwrap().minimized);
    // header-edge resize of the second track (rows: 144 + 28 = 172 .. )
    let y = 172.0 + 72.0 - 2.0;
    assert!(app.mouse_down(420.0, y));
    app.mouse_drag(420.0, y + 20.0);
    app.mouse_up();
    assert!(apply_ui_to_project(&app.studio, &mut p));
    assert_eq!(p.tracks.iter().find(|t| t.id == 2).unwrap().height, 92.0);
}

#[test]
fn automation_points_reach_the_project_and_the_engine_curve() {
    use yamaar_app::project_view::apply_ui_to_project;
    use yamaar_ui::app::StudioApp;
    let mut p = sample_project();
    let mut app = StudioApp::new();
    app.studio = studio_from_project(&p);
    assert!(app.context_click(420.0, 170.0));
    let e = app
        .menu_entries()
        .into_iter()
        .find(|e| e.0 == "Show automation lane")
        .unwrap();
    assert!(app.mouse_down(e.2.x + 10.0, e.2.y + 10.0));
    let g = yamaar_ui::studio::nav_geometry();
    let rows = yamaar_ui::studio::arrangement_rows(&app.studio);
    let y = 144.0 + rows[0].y + rows[0].base_h + 28.0;
    assert!(app.double_click(g.hbar.x + 100.0, y));
    assert!(app.double_click(g.hbar.x + 300.0, y - 20.0));
    assert!(apply_ui_to_project(&app.studio, &mut p));
    let t = p.tracks.iter().find(|t| t.id == 1).unwrap();
    let arr = t
        .raw
        .get("automation")
        .and_then(|v| v.as_arr())
        .expect("automation array saved");
    assert_eq!(arr.len(), 2);
    let curve = yamaar_engine::automation::Curve::from_points(
        t.raw.get("automation"),
        yamaar_engine::automation::Param::Volume,
        120.0,
        48000.0,
    );
    assert_eq!(curve.nodes.len(), 2);
    assert!(curve.nodes[0].frame < curve.nodes[1].frame);
    // reload: the same points come back; saved text round-trips
    let again = studio_from_project(&p);
    assert_eq!(again.tracks[0].lane.volume.len(), 2);
    // clearing removes the key
    app.studio.tracks[0].lane.volume.clear();
    assert!(apply_ui_to_project(&app.studio, &mut p));
    assert!(p
        .tracks
        .iter()
        .find(|t| t.id == 1)
        .unwrap()
        .raw
        .get("automation")
        .is_none());
}

#[test]
fn a_dropped_audio_file_becomes_an_asset_and_a_clip() {
    use yamaar_app::project_view::apply_ui_to_project;
    use yamaar_ui::app::StudioApp;
    let dir = std::env::temp_dir().join(format!("yamaar-drop-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let wav = dir.join("tone.wav");
    let mut buf = yamaar_media::AudioBuffer::new(8000, 1, 8000);
    for (i, s) in buf.channels[0].iter_mut().enumerate() {
        *s = (i as f32 * 0.05).sin() * 0.3;
    }
    std::fs::write(
        &wav,
        yamaar_media::wav::write(&buf, yamaar_media::SampleFormat::Pcm16, None).unwrap(),
    )
    .unwrap();
    let mut p = sample_project();
    let mut app = StudioApp::new();
    app.studio = studio_from_project(&p);
    let src = yamaar_app::browser_source::FsSource::without_prefs(dir.clone());
    assert_eq!(
        yamaar_ui::browser::BrowserSource::audio_seconds(&src, wav.to_str().unwrap()),
        Some(1.0)
    );
    // an audio row of the sample project
    // make the second track an audio track in both models
    p.tracks[1].kind = yamaar_model::TrackKind::Audio;
    app.studio = studio_from_project(&p);
    let row = app
        .studio
        .tracks
        .iter()
        .position(|t| t.kind == yamaar_ui::arrangement::RowKind::Audio);
    {
        let row = row.expect("an audio row");
        app.studio.clips.push(yamaar_ui::arrangement::ArrClip {
            id: 900,
            origin: 0,
            trim_beats: 0.0,
            row,
            start: 4.0,
            length: 2.0,
            name: "tone".into(),
            wave_seed: 1,
            selected: false,
            notes: Vec::new(),
            source: Some(wav.to_string_lossy().to_string()),
            pattern: 0,
            controls: Vec::new(),
            audio_edit: None,
        });
        assert!(apply_ui_to_project(&app.studio, &mut p));
        let c = p.clips.iter().find(|c| c.id == 900).expect("clip created");
        assert!(!c.asset_id.is_empty());
        let a = p
            .assets
            .iter()
            .find(|a| a.id == c.asset_id)
            .expect("asset created");
        assert_eq!(a.path, wav.to_string_lossy());
        assert!((a.duration_seconds - 1.0).abs() < 1e-6);
    }
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn fs_source_scans_sample_folders_and_keeps_them_between_runs() {
    use yamaar_ui::browser::BrowserSource;
    let root = std::env::temp_dir().join(format!("yamaar-fs-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(root.join("lib/Drums/Sub")).unwrap();
    std::fs::create_dir_all(root.join("lib/Empty")).unwrap();
    std::fs::write(root.join("lib/Drums/Kick.wav"), b"x").unwrap();
    std::fs::write(root.join("lib/Drums/Sub/Hat.wav"), b"x").unwrap();
    std::fs::write(root.join("lib/Top.aif"), b"x").unwrap();
    std::fs::write(root.join("lib/notes.txt"), b"x").unwrap();
    std::env::set_var("YAMAAR_CONFIG_DIR", root.join("cfg"));
    let lib = root.join("lib").to_string_lossy().to_string();
    {
        let s = yamaar_app::browser_source::FsSource::new();
        assert_eq!(s.list(4, None).unwrap().items.len(), 0);
        assert!(s.list(4, None).unwrap().hint.contains("No sample folders"));
        assert!(s.add_folder("/does/not/exist", false).is_err());
        s.add_folder(&lib, false).unwrap();
        assert!(s.add_folder(&lib, false).is_err(), "no duplicates");
        // the Browser's Samples category is a tree: the sample folder is one folder that opens in place
        let top = s.list(4, None).unwrap().items;
        assert_eq!(top.len(), 1);
        assert_eq!(
            (top[0].name.as_str(), top[0].kind.as_str()),
            ("lib", "folder")
        );
        let inside: Vec<_> = s
            .list(4, Some(&lib))
            .unwrap()
            .items
            .iter()
            .map(|i| i.name.clone())
            .collect();
        assert_eq!(inside, ["Drums", "Empty", "Top.aif"]);
        // the flat list of every audio file, which the Dashboard's Samples page shows, is unchanged
        let flat: Vec<_> = s.sample_files().iter().map(|i| i.name.clone()).collect();
        assert_eq!(flat, ["Hat.wav", "Kick.wav", "Top.aif"]);
        let packs = s.list(5, None).unwrap().items;
        assert_eq!(packs.len(), 1);
        assert_eq!(
            (packs[0].name.as_str(), packs[0].detail.as_str()),
            ("Drums", "Pack  -  2 audio files")
        );
        s.add_folder(&lib, true).unwrap();
        assert_eq!(s.list(7, None).unwrap().items[0].kind, "folder");
    }
    let k = yamaar_ui::browser::BrowserItem::new(
        "sample",
        "Kick.wav",
        "WAV  1 KB",
        &format!("{lib}/Drums/Kick.wav"),
    );
    {
        let s = yamaar_app::browser_source::FsSource::new();
        s.set_favorite(&k, true);
        s.set_favorite(&k, true);
        assert_eq!(s.favorites().len(), 1);
    }
    let fav = yamaar_app::browser_source::FsSource::new().favorites();
    assert_eq!((fav.len(), fav[0].name.as_str()), (1, "Kick.wav"));
    yamaar_app::browser_source::FsSource::new().set_favorite(&k, false);
    assert!(yamaar_app::browser_source::FsSource::new()
        .favorites()
        .is_empty());
    // a new instance reads the saved file
    let s2 = yamaar_app::browser_source::FsSource::new();
    assert_eq!(s2.sample_folders(), vec![lib.clone()]);
    s2.remove_folder(&lib, false);
    assert!(yamaar_app::browser_source::FsSource::new()
        .sample_folders()
        .is_empty());
    std::env::remove_var("YAMAAR_CONFIG_DIR");
    assert!(yamaar_app::preview::Preview::start("/no/such/file.wav", 0.8).is_err());
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn an_imported_midi_file_becomes_tracks_clips_and_notes_in_the_project() {
    use yamaar_app::project_view::apply_ui_to_project;
    use yamaar_ui::app::StudioApp;
    fn chunk(tag: &[u8], body: &[u8]) -> Vec<u8> {
        let mut v = tag.to_vec();
        v.extend((body.len() as u32).to_be_bytes());
        v.extend(body);
        v
    }
    let mut smf = chunk(b"MThd", &[0, 1, 0, 2, 0x01, 0xE0]);
    smf.extend(chunk(
        b"MTrk",
        &[
            0, 0xFF, 3, 4, b'H', b'o', b'o', b'k', 0, 0x90, 60, 64, 0x83, 0x60, 0x80, 60, 0, 0,
            0xFF, 0x2F, 0,
        ],
    ));
    smf.extend(chunk(
        b"MTrk",
        &[0, 0x90, 36, 127, 0x81, 0x70, 0x80, 36, 0, 0, 0xFF, 0x2F, 0],
    ));
    let dir = std::env::temp_dir().join(format!("yamaar-midi-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let file = dir.join("groove.mid");
    std::fs::write(&file, &smf).unwrap();
    let src = yamaar_app::browser_source::FsSource::without_prefs(dir.clone());
    let parts = yamaar_ui::browser::BrowserSource::read_midi(&src, file.to_str().unwrap()).unwrap();
    assert_eq!(parts.len(), 2);
    assert_eq!(parts[0].name, "Hook");
    assert!((parts[0].notes[0].1 - 64.0 / 127.0).abs() < 1e-6);
    assert_eq!(parts[1].notes[0].0, 36);
    let mut p = sample_project();
    let tracks = p.tracks.len();
    let mut app = StudioApp::new();
    app.studio = studio_from_project(&p);
    app.set_browser_source(Box::new(src));
    let item =
        yamaar_ui::browser::BrowserItem::new("file", "groove.mid", "MIDI", file.to_str().unwrap());
    app.import_midi_item(&item);
    assert!(apply_ui_to_project(&app.studio, &mut p));
    assert_eq!(p.tracks.len(), tracks + 2);
    let lead = p.tracks.iter().find(|t| t.name == "Hook").expect("track");
    let clip = p
        .clips
        .iter()
        .find(|c| c.track_id == lead.id)
        .expect("clip");
    assert_eq!(clip.start, 0.0);
    assert!(!clip.notes.is_empty());
    assert!(
        (clip.notes[0].velocity - 64.0 / 127.0).abs() < 1e-3,
        "{:?}",
        clip.notes
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn every_template_builds_a_consistent_project() {
    for name in yamaar_app::templates::NAMES {
        let p = yamaar_app::templates::build(name, 120.0, 4);
        assert_eq!(
            p.tracks.last().unwrap().kind,
            yamaar_model::TrackKind::Master,
            "{name}"
        );
        let ids: std::collections::HashSet<_> = p.tracks.iter().map(|t| t.id).collect();
        assert_eq!(ids.len(), p.tracks.len(), "{name}: unique ids");
        for t in &p.tracks {
            assert!(
                t.parent_id == -1 || ids.contains(&t.parent_id),
                "{name}: parent"
            );
            for s in &t.sends {
                assert!(ids.contains(&s.return_id), "{name}: send target");
            }
        }
        for c in &p.clips {
            assert!(ids.contains(&c.track_id), "{name}: clip track");
        }
        // survives the file format and maps into the Studio view
        let text = yamaar_project::write_project_string(&p);
        let back = yamaar_project::read_project_bytes(text.as_bytes()).unwrap();
        assert_eq!(back.tracks.len(), p.tracks.len());
        let s = studio_from_project(&back);
        assert_eq!(s.tracks.len(), p.tracks.len(), "{name}");
    }
    let mm = yamaar_app::templates::build("Music Production", 120.0, 3);
    assert_eq!(mm.tracks.len(), 11);
    assert_eq!(mm.clips.len(), 3);
    assert_eq!(mm.clips[0].length, 12.0);
    assert_eq!(
        yamaar_app::templates::build("Recording", 120.0, 4)
            .settings
            .bpm,
        100.0
    );
}

#[test]
fn the_shell_opens_the_demo_and_project_files_from_browser_requests() {
    use yamaar_ui::browser::ProjectRequest;
    let dir = std::env::temp_dir().join(format!("yamaar-open-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let file = dir.join("song.yamaar");
    std::fs::write(
        &file,
        yamaar_project::write_project_string(&sample_project()),
    )
    .unwrap();
    let Some(mut sh) = yamaar_app::gui::studio_shell::StudioShell::headless(1480, 900) else {
        return;
    };
    sh.app
        .project_requests
        .push(ProjectRequest::OpenFile(file.to_string_lossy().to_string()));
    sh.pump_project_requests();
    assert_eq!(sh.app.studio.header.project_name, "Sample Song");
    sh.app.project_requests.push(ProjectRequest::OpenDemo);
    sh.pump_project_requests();
    assert_eq!(sh.app.studio.header.project_name, "Neon Skyline");
    sh.app
        .project_requests
        .push(ProjectRequest::OpenFile("/nonexistent/x.yamaar".into()));
    sh.pump_project_requests();
    assert!(sh.app.studio.status_message.contains("nonexistent"));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn insert_effects_round_trip_through_the_project() {
    use yamaar_app::project_view::apply_ui_to_project;
    let mut p = sample_project();
    let mut s = studio_from_project(&p);
    s.tracks[0].lane.inserts = vec!["reverb".into(), "eq".into()];
    assert!(apply_ui_to_project(&s, &mut p));
    assert_eq!(
        p.tracks[0]
            .effects
            .iter()
            .map(|e| e.kind.tag().to_string())
            .collect::<Vec<_>>(),
        ["reverb", "eq"]
    );
    assert_eq!(p.tracks[0].effects[0].params.len(), 5);
    assert_eq!(p.tracks[0].effects[1].params.len(), 13);
    let back =
        yamaar_project::read_project_bytes(yamaar_project::write_project_string(&p).as_bytes())
            .unwrap();
    let s2 = studio_from_project(&back);
    assert_eq!(s2.tracks[0].lane.inserts, ["reverb", "eq"]);
    // reordering keeps the effects, removing drops them
    let mut s3 = s2;
    s3.tracks[0].lane.inserts = vec!["eq".into()];
    let mut p2 = back.clone();
    assert!(apply_ui_to_project(&s3, &mut p2));
    assert_eq!(p2.tracks[0].effects.len(), 1);
}

#[test]
fn an_added_insert_changes_the_rendered_audio() {
    use yamaar_app::project_view::apply_ui_to_project;
    use yamaar_engine::{render_project, MemorySources, RenderSettings};
    let mut p = sample_project();
    let src = MemorySources::default();
    let st = RenderSettings {
        sample_rate: 44100,
        tail_seconds: 0.5,
        ..Default::default()
    };
    let before = render_project(&p, &src, &st);
    let mut s = studio_from_project(&p);
    for tr in s.tracks.iter_mut().filter(|t| t.kind == RowKind::Midi) {
        tr.lane.inserts = vec!["delay".into()];
    }
    assert!(apply_ui_to_project(&s, &mut p));
    let after = render_project(&p, &src, &st);
    assert_ne!(before.audio.channels[0], after.audio.channels[0]);
}

#[test]
fn bypassed_and_reordered_inserts_reach_the_project() {
    use yamaar_app::project_view::apply_ui_to_project;
    let mut p = sample_project();
    let mut s = studio_from_project(&p);
    s.tracks[0].lane.inserts = vec!["delay".into(), "reverb".into()];
    assert!(apply_ui_to_project(&s, &mut p));
    s.tracks[0].lane.inserts = vec!["reverb".into(), "delay".into()];
    s.tracks[0].lane.insert_off = vec![false, true];
    assert!(apply_ui_to_project(&s, &mut p));
    let tags: Vec<_> = p.tracks[0]
        .effects
        .iter()
        .map(|e| (e.kind.tag().to_string(), e.bypassed))
        .collect();
    assert_eq!(
        tags,
        [("reverb".to_string(), false), ("delay".to_string(), true)]
    );
    let back = studio_from_project(
        &yamaar_project::read_project_bytes(yamaar_project::write_project_string(&p).as_bytes())
            .unwrap(),
    );
    assert_eq!(back.tracks[0].lane.insert_off, vec![false, true]);
}

#[test]
fn template_inserts_use_the_documented_settings() {
    let p = yamaar_app::templates::build("Mixing and Mastering", 120.0, 4);
    let master = p.tracks.last().unwrap();
    assert_eq!(master.effects.len(), 2);
    assert_eq!(master.effects[0].kind.tag(), "eq");
    let comp = &master.effects[1];
    assert!((comp.params[0] - 52.0 / 60.0).abs() < 1e-9); // -8 dB threshold
    assert!((comp.params[1] - (1.0f64 / 19.0).sqrt()).abs() < 1e-9); // 2:1
    let kick = p.tracks.iter().find(|t| t.name == "Kick").unwrap();
    assert_eq!(kick.effects.len(), 2);
    let bm = yamaar_app::templates::build("Beat Making", 120.0, 4);
    assert_eq!(
        bm.tracks
            .iter()
            .find(|t| t.name == "Drum Bus")
            .unwrap()
            .effects
            .len(),
        1
    );
    // the studio view lists them as inserts
    let s = studio_from_project(&p);
    assert_eq!(s.tracks.last().unwrap().lane.inserts, ["eq", "compressor"]);
}

#[test]
fn powered_off_inserts_reach_the_project() {
    use yamaar_app::project_view::apply_ui_to_project;
    let mut p = sample_project();
    let mut s = studio_from_project(&p);
    s.tracks[0].lane.inserts = vec!["eq".into()];
    s.tracks[0].lane.insert_disabled = vec![true];
    assert!(apply_ui_to_project(&s, &mut p));
    assert!(!p.tracks[0].effects[0].enabled);
    let back = studio_from_project(
        &yamaar_project::read_project_bytes(yamaar_project::write_project_string(&p).as_bytes())
            .unwrap(),
    );
    assert_eq!(back.tracks[0].lane.insert_disabled, vec![true]);
}

#[test]
fn edited_effect_parameters_reach_the_project_and_the_sound() {
    use yamaar_app::project_view::apply_ui_to_project;
    use yamaar_engine::{render_project, MemorySources, RenderSettings};
    let mut p = sample_project();
    let mut s = studio_from_project(&p);
    s.tracks[0].lane.inserts = vec!["compressor".into()];
    assert!(apply_ui_to_project(&s, &mut p));
    assert_eq!(p.tracks[0].effects[0].params.len(), 6);
    s.tracks[0].lane.ensure_params();
    s.tracks[0].lane.insert_params[0][0] = 0.1; // threshold -54 dB
    s.tracks[0].lane.insert_params[0][1] = 1.0; // 20:1
    s.tracks[0].lane.insert_params[0][4] = 1.0; // +24 dB makeup
    assert!(apply_ui_to_project(&s, &mut p));
    assert!((p.tracks[0].effects[0].params[0] - 0.1).abs() < 1e-6);
    let back = studio_from_project(
        &yamaar_project::read_project_bytes(yamaar_project::write_project_string(&p).as_bytes())
            .unwrap(),
    );
    assert!((back.tracks[0].lane.params_of(0)[1] - 1.0).abs() < 1e-6);
    // an unchanged state is not written again
    assert!(!apply_ui_to_project(&back, &mut p.clone()));
    // the compressor with extreme settings changes the render against the default one
    let st = RenderSettings {
        sample_rate: 44100,
        tail_seconds: 0.2,
        ..Default::default()
    };
    let src = MemorySources::default();
    let heavy = render_project(&p, &src, &st);
    s.tracks[0].lane.insert_params[0][0] = 1.0;
    s.tracks[0].lane.insert_params[0][1] = 0.0;
    s.tracks[0].lane.insert_params[0][4] = 0.0;
    let mut p2 = p.clone();
    assert!(apply_ui_to_project(&s, &mut p2));
    let light = render_project(&p2, &src, &st);
    assert_ne!(heavy.audio.channels[0], light.audio.channels[0]);
}

#[test]
fn beat_making_template_has_the_rack_and_a_pattern_clip() {
    let p = yamaar_app::templates::build("Beat Making", 140.0, 4);
    let st = studio_from_project(&p);
    assert_eq!(st.rack.channels.len(), 5);
    assert_eq!(
        st.rack
            .patterns
            .iter()
            .map(|x| x.name.as_str())
            .collect::<Vec<_>>(),
        ["Beat 1", "Fill"]
    );
    let bus = p.tracks.iter().find(|t| t.name == "Drum Bus").unwrap().id;
    assert!(st.rack.channels.iter().all(|c| c.route_track == bus));
    assert_eq!(st.rack.step(1, 0), (true, 110));
    assert_eq!(st.rack.step(5, 14), (true, 80));
    assert!(p
        .clips
        .iter()
        .any(|c| c.kind == yamaar_model::ClipKind::Pattern && c.raw.get("patternId").is_some()));
}

#[test]
fn rack_edits_reach_the_project_and_survive_a_save() {
    let mut p = yamaar_app::templates::build("Beat Making", 140.0, 4);
    let mut st = studio_from_project(&p);
    // no change: nothing to write
    assert!(!yamaar_app::project_view::apply_ui_to_project(&st, &mut p));
    st.rack.toggle_step(2, 1);
    st.rack.set_step_velocity(1, 0, 64);
    st.rack.channels[3].mute = true;
    st.rack.add_pattern();
    st.rack.rename_pattern("Verse");
    assert!(yamaar_app::project_view::apply_ui_to_project(&st, &mut p));
    assert!(
        !yamaar_app::project_view::apply_ui_to_project(&st, &mut p),
        "second write finds nothing new"
    );
    let text = yamaar_project::write_project_string(&p);
    let q = yamaar_project::read_project_str(&text).unwrap();
    let mut back = studio_from_project(&q);
    assert_eq!(
        back.rack.pattern().unwrap().name,
        "Verse",
        "the selected pattern is saved"
    );
    back.rack.selected_pattern = 1;
    assert_eq!(back.rack.step(2, 1), (true, 100));
    assert_eq!(back.rack.step(1, 0), (true, 64));
    assert!(back.rack.channels[3].mute);
    assert_eq!(back.rack.patterns.len(), 3);
    assert_eq!(back.rack.patterns[2].name, "Verse");
}

#[test]
fn a_placed_pattern_becomes_a_pattern_clip_in_the_project() {
    use yamaar_app::project_view::apply_ui_to_project;
    use yamaar_model::ClipKind;
    let mut p = yamaar_app::templates::build("Beat Making", 120.0, 4);
    let mut st = studio_from_project(&p);
    let beats = st
        .clips
        .iter()
        .find(|c| c.pattern > 0)
        .expect("template pattern clip reads back with its pattern id");
    let (row, pid) = (beats.row, beats.pattern);
    let before = p.clips.len();
    st.clips.push(yamaar_ui::arrangement::ArrClip {
        id: 9001,
        origin: 0,
        trim_beats: 0.0,
        row,
        start: 16.0,
        length: 4.0,
        name: "Fill".into(),
        wave_seed: 1,
        selected: false,
        notes: Vec::new(),
        source: None,
        pattern: pid,
        controls: Vec::new(),
        audio_edit: None,
    });
    assert!(apply_ui_to_project(&st, &mut p));
    assert_eq!(p.clips.len(), before + 1);
    let c = p.clips.iter().find(|c| c.id == 9001).unwrap();
    assert_eq!(c.kind, ClipKind::Pattern);
    assert_eq!(
        c.raw.get("patternId").and_then(|v| v.as_f64()),
        Some(pid as f64)
    );
    assert_eq!(c.start, 16.0);
}

#[test]
fn a_compressor_sidechain_made_in_the_ui_is_saved_in_the_project_file() {
    use yamaar_app::project_view::apply_ui_to_project;
    let mut p = yamaar_app::templates::build("Beat Making", 120.0, 4);
    let mut st = studio_from_project(&p);
    let (ti, slot) = st
        .tracks
        .iter()
        .enumerate()
        .find_map(|(i, t)| {
            t.lane
                .inserts
                .iter()
                .position(|x| x == "compressor")
                .map(|s| (i, s))
        })
        .expect("template has a compressor");
    let src = st
        .tracks
        .iter()
        .find(|t| t.id != st.tracks[ti].id && t.kind == yamaar_ui::arrangement::RowKind::Audio)
        .map(|t| t.id)
        .unwrap_or(st.tracks[0].id);
    st.tracks[ti].lane.insert_sc = vec![(-1, true); st.tracks[ti].lane.inserts.len()];
    st.tracks[ti].lane.insert_sc[slot] = (src, true);
    assert!(apply_ui_to_project(&st, &mut p));
    let tid = st.tracks[ti].id;
    let e = p
        .tracks
        .iter()
        .find(|t| t.id == tid)
        .unwrap()
        .effects
        .iter()
        .find(|e| e.kind == yamaar_model::EffectKind::Compressor)
        .unwrap();
    let o = e
        .raw
        .get("sidechain")
        .and_then(|v| v.as_obj())
        .expect("sidechain object");
    assert_eq!(o.get("track").and_then(|v| v.as_f64()), Some(src as f64));
    // and it reads back
    let st2 = studio_from_project(&p);
    assert_eq!(st2.tracks[ti].lane.sc_of(slot), (src, true));
}

#[test]
fn a_sidechain_to_a_missing_or_own_track_is_dropped_on_load() {
    use yamaar_app::project_view::apply_ui_to_project;
    let mut p = yamaar_app::templates::build("Beat Making", 120.0, 4);
    let mut st = studio_from_project(&p);
    let (ti, slot) = st
        .tracks
        .iter()
        .enumerate()
        .find_map(|(i, t)| {
            t.lane
                .inserts
                .iter()
                .position(|x| x == "compressor")
                .map(|s| (i, s))
        })
        .expect("template has a compressor");
    let n = st.tracks[ti].lane.inserts.len();
    st.tracks[ti].lane.insert_sc = vec![(-1, true); n];
    st.tracks[ti].lane.insert_sc[slot] = (987_654, true); // no such track
    assert!(apply_ui_to_project(&st, &mut p));
    let st2 = studio_from_project(&p);
    assert_eq!(
        st2.tracks[ti].lane.sc_of(slot),
        (-1, true),
        "missing source dropped"
    );
    st.tracks[ti].lane.insert_sc[slot] = (st.tracks[ti].id, true); // its own track
    assert!(apply_ui_to_project(&st, &mut p));
    let st3 = studio_from_project(&p);
    assert_eq!(
        st3.tracks[ti].lane.sc_of(slot),
        (-1, true),
        "self sidechain dropped"
    );
}

#[test]
fn removed_clips_are_kept_and_come_back_unchanged() {
    use yamaar_app::project_view::apply_ui_to_project_keeping;
    let mut p = sample_project();
    let original = p.clips[0].clone();
    let mut st = studio_from_project(&p);
    let mut removed = Vec::new();
    st.clips.retain(|c| c.id != original.id);
    assert!(apply_ui_to_project_keeping(&st, &mut p, &mut removed));
    assert_eq!(p.clips.len(), 1);
    assert_eq!(removed.len(), 1, "the removed clip is kept");
    // undo: the Studio shows the clip again
    let st = studio_from_project(&{
        let mut q = p.clone();
        q.clips.push(original.clone());
        q
    });
    assert!(apply_ui_to_project_keeping(&st, &mut p, &mut removed));
    assert!(removed.is_empty());
    let back = p.clips.iter().find(|c| c.id == original.id).unwrap();
    assert_eq!(back.notes.len(), original.notes.len(), "notes are kept");
    assert_eq!(back.asset_id, original.asset_id);
}

#[test]
fn effect_lanes_reach_the_project_follow_their_insert_and_survive_save_and_load() {
    use yamaar_app::project_view::apply_ui_to_project;
    use yamaar_ui::studio::{AutoPoint, EffectLane};
    let mut p = sample_project();
    let mut s = studio_from_project(&p);
    s.tracks[0].lane.inserts = vec!["delay".into(), "reverb".into()];
    s.tracks[0].lane.effect_lanes = vec![EffectLane {
        slot: 1,
        param: 2,
        points: vec![
            AutoPoint {
                beat: 0.0,
                value: 0.2,
            },
            AutoPoint {
                beat: 4.0,
                value: 0.9,
            },
        ],
    }];
    assert!(apply_ui_to_project(&s, &mut p));
    let reverb = &p.tracks[0].effects[1];
    assert_eq!(reverb.kind.tag(), "reverb");
    let lanes = reverb
        .raw
        .get("automation")
        .and_then(|v| v.as_arr())
        .unwrap();
    assert_eq!(lanes.len(), 1);
    let lane = lanes[0].as_obj().unwrap();
    assert_eq!(lane.get("param").unwrap().f64_or(-1.0), 2.0);
    assert_eq!(lane.get("points").unwrap().as_arr().unwrap().len(), 2);
    assert!(
        !apply_ui_to_project(&s, &mut p),
        "nothing changed the second time"
    );

    // saved and loaded: the lane is back on the same slot
    let q = yamaar_project::read_project_str(&yamaar_project::write_project_string(&p)).unwrap();
    let back = studio_from_project(&q);
    assert_eq!(
        back.tracks[0].lane.effect_lanes,
        s.tracks[0].lane.effect_lanes
    );

    // the insert moves up one place in the UI: the lane goes with it
    let mut s2 = back;
    s2.tracks[0].lane.inserts = vec!["reverb".into(), "delay".into()];
    s2.tracks[0].lane.effect_lanes_swap(0, 1);
    let mut q2 = q.clone();
    assert!(apply_ui_to_project(&s2, &mut q2));
    assert_eq!(q2.tracks[0].effects[0].kind.tag(), "reverb");
    assert!(q2.tracks[0].effects[0].raw.get("automation").is_some());
    assert!(q2.tracks[0].effects[1].raw.get("automation").is_none());

    // clearing the lane removes the key
    s2.tracks[0].lane.effect_lanes.clear();
    assert!(apply_ui_to_project(&s2, &mut q2));
    assert!(q2.tracks[0].effects[0].raw.get("automation").is_none());
}

#[test]
fn a_recorded_effect_lane_changes_the_render() {
    use yamaar_app::project_view::apply_ui_to_project;
    use yamaar_ui::studio::{AutoPoint, EffectLane};
    let mut p = sample_project();
    let src = yamaar_engine::MemorySources::new();
    let st = yamaar_engine::RenderSettings {
        sample_rate: 44100,
        tail_seconds: 0.5,
        ..Default::default()
    };
    let mut s = studio_from_project(&p);
    for tr in s.tracks.iter_mut().filter(|t| t.kind == RowKind::Midi) {
        tr.lane.inserts = vec!["delay".into()];
    }
    assert!(apply_ui_to_project(&s, &mut p));
    let before = yamaar_engine::render_project(&p, &src, &st);
    for tr in s.tracks.iter_mut().filter(|t| t.kind == RowKind::Midi) {
        // delay wet level (param 2) automated to 1.0 from the start
        tr.lane.effect_lanes = vec![EffectLane {
            slot: 0,
            param: 2,
            points: vec![AutoPoint {
                beat: 0.0,
                value: 1.0,
            }],
        }];
    }
    assert!(apply_ui_to_project(&s, &mut p));
    let after = yamaar_engine::render_project(&p, &src, &st);
    assert_ne!(before.audio.channels[0], after.audio.channels[0]);
}

/// P2: an edit is built on the builder thread. `request_update` returns without building, the result is handed over by
/// `poll`, and a second request made while the first is pending replaces it (the newest project wins).
#[test]
fn a_requested_update_is_built_off_the_calling_thread_and_the_newest_wins() {
    use yamaar_audio_io::manual::ManualBackend;
    let p = sample_project();
    let be = ManualBackend::default();
    let mut e =
        EngineBridge::open_with(&be, &p, std::path::Path::new("."), 48000, 256, None).unwrap();
    e.send(TransportRequest::Play);
    let render = |n: usize| -> f32 {
        let cb = be.last.lock().unwrap().clone().unwrap();
        let mut cb = cb.lock().unwrap();
        let mut peak = 0.0f32;
        for _ in 0..n {
            let mut out = vec![0.0f32; 512];
            cb.process(&mut out, 2);
            peak = out.iter().fold(peak, |m, v| m.max(v.abs()));
        }
        peak
    };
    assert!(render(200) > 0.0, "the sample song makes sound");

    let mut empty = p.clone();
    empty.clips.clear();
    let t0 = Instant::now();
    e.request_update(&p); // replaced by the next request
    e.request_update(&empty);
    assert!(
        t0.elapsed() < Duration::from_millis(200),
        "request_update must not build"
    );
    // (whether the build is still pending here depends on how fast the builder thread runs; not asserted)
    let end = Instant::now() + Duration::from_secs(10);
    while e.build_pending() {
        assert!(Instant::now() < end, "the build never finished");
        std::thread::sleep(Duration::from_millis(2));
    }
    // the swap happens at the next callback, with a short crossfade: after a few blocks only silence remains
    render(8);
    let after = render(200);
    assert_eq!(after, 0.0, "the newest (empty) project is playing");
}

/// A build made on the calling thread overtakes whatever the builder thread was asked for: nothing is pending after it, also
/// when the builder thread has worked before (it is what a plug-in's new latency does after any earlier edit).
#[test]
fn a_build_on_the_calling_thread_leaves_nothing_pending() {
    use yamaar_audio_io::manual::ManualBackend;
    let p = sample_project();
    let be = ManualBackend::default();
    let mut e =
        EngineBridge::open_with(&be, &p, std::path::Path::new("."), 48000, 256, None).unwrap();
    let mut empty = p.clone();
    empty.clips.clear();
    e.request_update(&empty);
    let end = Instant::now() + Duration::from_secs(10);
    while e.build_pending() {
        assert!(Instant::now() < end, "the build never finished");
        std::thread::sleep(Duration::from_millis(2));
    }
    e.update_project(&p);
    assert!(!e.build_pending(), "the newest project was handed over");
    // and the builder thread still works after that
    e.request_update(&empty);
    let end = Instant::now() + Duration::from_secs(10);
    while e.build_pending() {
        assert!(Instant::now() < end, "the next build never finished");
        std::thread::sleep(Duration::from_millis(2));
    }
}
