//! A hosted instrument plug-in as a Beat Station channel, through the real shell, the scan worker, the plug-in process and the
//! project file (our fixture synth, compiled here; no third-party plug-in): added from the channel menu, played by the steps of a
//! pattern through the channel's Mixer Insert, and saved with its settings.

mod hosted;

use hosted::{click, pick, shell_with_plugins, until};
use std::time::Duration;
use yamaar_edit::manager::ProjectCommand as C;
use yamaar_model::ids::{ChannelId, InsertNo, PatternId};
use yamaar_model::rack::{Output, Rack};
use yamaar_model::rack_instruments::{plugin_of, plugins, strip_id, PLUGIN};
use yamaar_model::{Clip, ClipKind, Project, Track, TrackKind};
use yamaar_ui::beatstation as bs;

#[test]
fn an_instrument_plugin_is_a_beat_station_channel_played_by_steps() {
    let dir = std::env::temp_dir().join(format!("yamaar-rack-plugins-{}", std::process::id()));
    let mut sh = shell_with_plugins(&dir);
    let mut p = Project::new("p", "P");
    p.version = yamaar_project::migrate::TARGET_VERSION;
    p.settings.bpm = 120.0;
    p.tracks = vec![
        Track::new(1, "Beats", TrackKind::Pattern),
        Track::new(2, "Master", TrackKind::Master),
    ];
    yamaar_model::rack::add_pattern(&mut p).unwrap();
    let mut c = Clip::new_audio(10, 1, "", 0.0, 4.0);
    c.kind = ClipKind::Pattern;
    c.raw.set("patternId", yamaar_core::Value::Num(1.0));
    c.beat_lab_lane = 1;
    p.clips.push(c);
    let path = dir.join("song.yamaar");
    std::fs::write(&path, yamaar_project::write_project_string(&p)).unwrap();
    sh.load_project(path.to_str().unwrap(), true).unwrap();
    sh.app
        .menu_command(yamaar_ui::appmenu::cmd::VIEW_ALL_INSERTS);
    assert!(sh.app.studio.all_inserts);
    let rack = |sh: &yamaar_app::gui::studio_shell::StudioShell| {
        Rack::read(&sh.project().unwrap().raw).unwrap()
    };

    // Beat Station: "+ add channel > Instrument plug-ins > YamAar Test Synth"
    sh.app.studio.open_page = 5;
    sh.pump(Some(Duration::ZERO));
    let zone = yamaar_ui::studio::lower_zone_rect();
    let b = bs::add_channel_btn(sh.app.studio.rack.channels.len());
    click(&mut sh, zone.x + b.x + 8.0, zone.y + b.y + 8.0);
    pick(&mut sh, &["Instrument plug-ins", "YamAar Test Synth"]);
    until(&mut sh, "the channel", |sh| {
        !sh.app.studio.rack.channels.is_empty()
    });
    let c = rack(&sh).channels[0].clone();
    assert_eq!(
        (c.source.as_str(), c.name.as_str()),
        (PLUGIN, "YamAar Test Synth")
    );
    let (id, plugin) = (c.id, plugin_of(&c).unwrap());
    assert!(sh.app.undo());
    assert!(rack(&sh).channels.is_empty());
    assert!(sh.app.redo());
    assert_eq!(plugin_of(&rack(&sh).channels[0]), Some(plugin.clone()));

    // two steps, into Insert 2 at half volume
    for step in [0, 8] {
        let set = C::SetStep {
            pattern: PatternId::new(1),
            channel: id,
            step,
            state: Some((100, true)),
        };
        sh.app.apply_command(set).unwrap();
    }
    let out = C::SetChannelOutput {
        channel: id,
        output: Output::Insert(InsertNo::new(2).unwrap()),
    };
    sh.app.apply_command(out).unwrap();
    sh.app.sync_to_model();
    assert_eq!(
        plugins(sh.project().unwrap()),
        [(strip_id(id), plugin.clone())]
    );

    // the engine plays it with the export's renderer, and the Insert's fader is in the path
    let reg = yamaar_app::plugins::existing().expect("a registry exists now");
    let render = |p: &Project| {
        let offline = reg.offline_provider(yamaar_plugin_engine::OfflineState::FromProject);
        let set = yamaar_engine::RenderSettings {
            sample_rate: 48000,
            ..Default::default()
        };
        let srcs = yamaar_engine::MemorySources::new();
        let r = yamaar_engine::render_project_with(p, &srcs, &set, Some(&offline));
        assert!(r.warnings.is_empty(), "{:?}", r.warnings);
        r.audio.channels[0].clone()
    };
    let level = |v: &[f32], beat: f64| {
        let at = (beat * 24_000.0) as usize;
        v[at..at + 2400].iter().fold(0.0f32, |m, x| m.max(x.abs()))
    };
    let full = render(sh.project().unwrap());
    // steps 1 and 9 are at beats 0 and 2 and last a quarter of a beat
    assert!(level(&full, 0.05) > 0.01 && level(&full, 2.05) > 0.01);
    assert!(level(&full, 1.0) < 1e-6 && level(&full, 3.5) < 1e-6);
    let mut quiet = sh.project().unwrap().clone();
    let mut s = yamaar_model::inserts::insert_settings(&quiet, 2);
    s.volume = 0.5;
    yamaar_model::inserts::set_insert_settings(&mut quiet, 2, s).unwrap();
    let ratio = level(&render(&quiet), 0.05) / level(&full, 0.05);
    assert!((ratio - 0.5).abs() < 0.01, "{ratio}");

    // live: the instance has the strip's key, and its settings go into the file
    let set = yamaar_engine::RenderSettings::default();
    let srcs = yamaar_engine::MemorySources::new();
    let _live = reg.live_renderer(sh.project().unwrap(), &srcs, &set);
    let key = (strip_id(ChannelId::new(id.get())), plugin.id);
    assert!(reg.keys().contains(&key), "{:?}", reg.keys());
    // the keyboard plays it as well, with the transport stopped (ADR-0024); at the pace of a sound card, since the plug-in runs in
    // its own process
    let set_live = yamaar_engine::RenderSettings {
        live_channel: Some(id.get()),
        ..set
    };
    let mut live = reg.live_renderer(sh.project().unwrap(), &srcs, &set_live);
    let mut play = |note: Option<bool>| {
        if let Some(on) = note {
            assert!(live.live_event(yamaar_engine::hosted::LiveNote {
                pitch: 60,
                velocity: 1.0,
                on,
            }));
        }
        let mut peak = 0.0f32;
        for _ in 0..20 {
            let (mut l, mut r) = (vec![0.0f32; 480], vec![0.0f32; 480]);
            live.render_live(0, 480, &[], false, &mut l, &mut r);
            peak = l.iter().fold(0.0, |m, x| m.max(x.abs()));
            std::thread::sleep(Duration::from_millis(10));
        }
        peak
    };
    assert!(play(None) < 1e-6);
    assert!(play(Some(true)) > 0.01, "a held key sounds");
    assert!(play(Some(false)) < 1e-4, "and ends with the key");
    drop(live);
    let mut saved = sh.project().unwrap().clone();
    assert!(reg.capture_state(&mut saved).is_empty());
    let text = yamaar_project::write_project_string(&saved);
    let back = yamaar_project::read_project_bytes(text.as_bytes()).unwrap();
    assert_eq!(plugins(&back).len(), 1);
    assert_eq!(level(&render(&back), 0.05), level(&full, 0.05));
    let _ = std::fs::remove_dir_all(&dir);
}
