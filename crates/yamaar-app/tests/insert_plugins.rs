//! A hosted plug-in on a fixed Mixer Insert, through the real shell, the scan worker, the plug-in process and the project file
//! (our fixture bundle, compiled here; no third-party plug-in). Beat Lab's Insert menu adds it, its panel reaches the plug-in, the
//! engine plays it, its settings are saved, and Studio Mode shows the same chain.

mod hosted;

use hosted::{click, pick, shell_with_plugins, until};
use std::time::Duration;
use yamaar_app::gui::studio_shell::StudioShell;
use yamaar_edit::manager::ProjectCommand as C;
use yamaar_model::ids::{ClipId, InsertNo};
use yamaar_model::routing::ChannelRef;
use yamaar_model::{strip, Asset, Clip, EffectKind, Project, Track, TrackKind};
use yamaar_ui::hostparams::rows;
use yamaar_ui::studio::{lower_zone_rect, plugins_state};

#[test]
fn a_plugin_on_an_insert_is_added_heard_turned_saved_and_seen_in_both_modes() {
    let dir = std::env::temp_dir().join(format!("yamaar-insert-plugins-{}", std::process::id()));
    let mut sh = shell_with_plugins(&dir);
    let mut p = Project::new("p", "P");
    p.version = yamaar_project::migrate::TARGET_VERSION;
    p.tracks = vec![
        Track::new(1, "Vox", TrackKind::Audio),
        Track::new(2, "Master", TrackKind::Master),
    ];
    p.assets.push(Asset {
        id: "a".into(),
        storage: "external".into(),
        path: "a.wav".into(),
        relative_path: "a.wav".into(),
        sample_rate: 48000.0,
        duration_seconds: 1.0,
        channels: 2,
        raw: yamaar_core::Obj::new(),
    });
    let mut c = Clip::new_audio(10, 1, "a", 0.0, 2.0);
    c.beat_lab_lane = 1;
    p.clips.push(c);
    let path = dir.join("song.yamaar");
    std::fs::write(&path, yamaar_project::write_project_string(&p)).unwrap();
    sh.load_project(path.to_str().unwrap(), true).unwrap();
    sh.pump(Some(Duration::ZERO));
    let route = C::AssignClipInsert {
        clip: ClipId::new(10),
        insert: InsertNo::new(3).unwrap(),
    };
    sh.app.apply_command(route).unwrap();

    // All Mixer Inserts: Insert 3, Plugins tab, "+ Add Plugin > Installed plug-ins > YamAar Test Gain"
    sh.app
        .menu_command(yamaar_ui::appmenu::cmd::VIEW_ALL_INSERTS);
    assert!(sh.app.studio.all_inserts);
    sh.app.select_insert(3);
    sh.app.studio.open_page = 3;
    sh.pump(Some(Duration::ZERO));
    let zone = lower_zone_rect();
    let add = yamaar_ui::plugins::add_button();
    click(&mut sh, zone.x + add.x + 8.0, zone.y + add.y + 8.0);
    let undo_steps = sh.app.manager.as_ref().unwrap().depth();
    pick(&mut sh, &["Installed plug-ins", "YamAar Test Gain"]);
    until(&mut sh, "the plug-in", |sh| {
        !sh.app.studio.inserts.record(3).effect_tags.is_empty()
    });
    assert_eq!(sh.app.manager.as_ref().unwrap().depth(), undo_steps + 1);
    let chain = |sh: &StudioShell| {
        let p = sh.project().unwrap();
        strip::strip(p, ChannelRef::Insert(3))
            .unwrap()
            .effects
            .clone()
    };
    let fx = chain(&sh);
    assert_eq!((fx.len(), &fx[0].kind), (1, &EffectKind::Plugin));
    let s = plugins_state(&sh.app.studio);
    assert_eq!(s.title, "Insert 3");
    assert_eq!(s.cards[0].name, "YamAar Test Gain");
    let mixer = yamaar_ui::studio::insert_strip(&sh.app.studio, 3);
    assert_eq!(mixer.inserts[0].as_deref(), Some("YamAar Test Gain"));

    // the engine loads it on that strip, and a track added later moves nothing
    let reg = yamaar_app::plugins::existing().expect("a registry exists now");
    let mut tone = yamaar_media::AudioBuffer::new(48000, 2, 48000);
    for ch in &mut tone.channels {
        ch.fill(0.5);
    }
    let mut srcs = yamaar_engine::MemorySources::new();
    srcs.insert("a", tone);
    let set = yamaar_engine::RenderSettings {
        sample_rate: 48000,
        ..Default::default()
    };
    let strip_id = yamaar_model::inserts::standalone_strip_id(sh.project().unwrap(), 3);
    let key = (strip_id, fx[0].id);
    let mut live = reg.live_renderer(sh.project().unwrap(), &srcs, &set);
    assert!(reg.keys().contains(&key), "{:?} {key:?}", reg.keys());
    let later = C::AddTrack {
        index: 1,
        track: Box::new(Track::new(9, "Later", TrackKind::Audio)),
    };
    sh.app.apply_command(later).unwrap();
    assert_eq!(
        yamaar_model::inserts::standalone_strip_id(sh.project().unwrap(), 3),
        strip_id
    );
    sh.app.select_insert(3);

    // the panel: the plug-in's own parameters; a press at 80 % of Gain reaches the plug-in and is heard
    until(&mut sh, "the parameters", |sh| {
        sh.app
            .studio
            .inserts
            .plugin(3, key.1)
            .is_some_and(|h| !h.params.is_empty())
    });
    let params = |sh: &StudioShell| {
        sh.app
            .studio
            .inserts
            .plugin(3, key.1)
            .unwrap()
            .params
            .clone()
    };
    let at = params(&sh).iter().position(|q| q.name == "Gain").unwrap();
    // at the pace of a sound card: the plug-in runs in its own process and is one block behind
    let mut level = |from: i64| {
        let (mut l, mut r) = (vec![0.0f32; 480], vec![0.0f32; 480]);
        for k in 0..30 {
            live.render_chunk(from + k * 480, 480, &mut l, &mut r);
            std::thread::sleep(Duration::from_millis(10));
        }
        l[400]
    };
    let before = level(0);
    let card = yamaar_ui::plugins::editor_rect(zone.w, zone.h);
    let slider = rows(card, 0, params(&sh).len())[at].track;
    click(
        &mut sh,
        zone.x + slider.x + slider.w * 0.8,
        zone.y + slider.y + 5.0,
    );
    let want = f64::from(params(&sh)[at].value);
    assert!((want - 0.8).abs() < 0.03, "{want}");
    let after = level(14_400);
    assert!((reg.parameter_value(key, 100).unwrap() - want).abs() < 1e-6);
    assert!(before > 0.01 && after > before * 2.0, "{before} {after}");

    // saved with the project: a new instance made from the file has the setting
    let mut saved = sh.project().unwrap().clone();
    assert!(reg.capture_state(&mut saved).is_empty());
    let text = yamaar_project::write_project_string(&saved);
    let back = yamaar_project::read_project_bytes(text.as_bytes()).unwrap();
    let offline = reg.offline_provider(yamaar_plugin_engine::OfflineState::FromProject);
    let out = yamaar_engine::render_project_with(&back, &srcs, &set, Some(&offline));
    assert!(out.warnings.is_empty(), "{:?}", out.warnings);
    let heard = out.audio.channels[0][20_000];
    assert!((heard - after).abs() < 0.01, "{heard} {after}");

    // an automation clip drives the plug-in's parameter on the Insert, after a tempo change as well (ADR-0025, ADR-0026): at 120 BPM
    // up to beat 1 and at 60 BPM from there on, the jump at beat 1.25 is at frame 36000 (at one tempo it would be at 30000)
    let mut song = back.clone();
    song.settings.bpm = 120.0;
    yamaar_model::tempo::set(&mut song, 1.0, 60.0).unwrap();
    let gain = yamaar_model::fx::AutoTarget::Effect {
        channel: ChannelRef::Insert(3),
        effect: key.1,
        param: 100,
    };
    let point = |beat: f64, value: f64| yamaar_model::fx::AutoPoint {
        beat,
        value,
        curve: Some(yamaar_model::fx::Curve::Hold),
    };
    let points = Some(vec![point(0.0, 0.25), point(1.25, 0.75)]);
    yamaar_model::autoclip::add(&mut song, gain, "Gain", (0.0, 4.0), points, (0, 1)).unwrap();
    let out = yamaar_engine::render_project_with(&song, &srcs, &set, Some(&offline));
    assert!(out.warnings.is_empty(), "{:?}", out.warnings);
    let at = |frame: usize| out.audio.channels[0][frame];
    assert!(at(33_000) > 0.01, "{}", at(33_000));
    let jump = at(40_000) / at(33_000);
    assert!((jump - 3.0).abs() < 0.05, "from 0.25 to 0.75: {jump}");

    // the Mixer back on the tracks: the same chain; bypass there is bypass here, and undo takes it back
    sh.app
        .menu_command(yamaar_ui::appmenu::cmd::VIEW_ALL_INSERTS);
    for t in sh.app.studio.tracks.iter_mut() {
        t.header.selected = false;
    }
    sh.app.select_insert(3);
    sh.pump(Some(Duration::ZERO));
    assert_eq!(
        plugins_state(&sh.app.studio).cards[0].name,
        "YamAar Test Gain"
    );
    let card = yamaar_ui::plugins::card_rects(1)[0].bypass;
    click(
        &mut sh,
        zone.x + card.x + card.w * 0.5,
        zone.y + card.y + card.h * 0.5,
    );
    assert!(chain(&sh)[0].bypassed);
    assert!(sh.app.undo());
    assert!(!chain(&sh)[0].bypassed);
    let _ = std::fs::remove_dir_all(&dir);
}
