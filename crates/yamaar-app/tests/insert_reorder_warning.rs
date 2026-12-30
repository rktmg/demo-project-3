//! The warning before two hosted plug-ins change places while the song plays, through the real shell, scan worker and plug-in
//! process. With a sound device it follows the change-over to the end; without one it claims nothing.

mod hosted;

use hosted::{click, pick, shell_with_plugins, until};
use std::time::Duration;
use yamaar_app::gui::studio_shell::StudioShell;
use yamaar_edit::manager::ProjectCommand as C;
use yamaar_model::ids::{ClipId, InsertNo};
use yamaar_model::routing::ChannelRef;
use yamaar_model::{strip, Asset, Clip, Project, Track, TrackKind};
use yamaar_ui::studio::lower_zone_rect;

/// Two plug-ins of one Insert change places from the strip's menu while the song plays: the program asks first, going by
/// what the host knows about the loaded instances (they run in workers), Cancel leaves the order, OK moves, and it says the
/// new order plays only once the engine says so.
#[test]
fn moving_a_plugin_while_playing_is_asked_about_and_can_be_cancelled() {
    let dir = std::env::temp_dir().join(format!("yamaar-insert-reorder-{}", std::process::id()));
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
    let mut c = Clip::new_audio(10, 1, "a", 0.0, 64.0);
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
    sh.app
        .menu_command(yamaar_ui::appmenu::cmd::VIEW_ALL_INSERTS);
    sh.app.select_insert(3);
    sh.app.studio.open_page = 3;
    sh.pump(Some(Duration::ZERO));
    let zone = lower_zone_rect();
    let add = yamaar_ui::plugins::add_button();
    for n in 1..=2 {
        click(&mut sh, zone.x + add.x + 8.0, zone.y + add.y + 8.0);
        pick(&mut sh, &["Installed plug-ins", "YamAar Test Gain"]);
        until(&mut sh, "the plug-in", |sh| {
            sh.app.studio.inserts.record(3).effect_tags.len() == n
        });
    }
    let order = |sh: &StudioShell| -> Vec<i64> {
        strip::strip(sh.project().unwrap(), ChannelRef::Insert(3))
            .unwrap()
            .effects
            .iter()
            .map(|e| e.id)
            .collect()
    };
    let before = order(&sh);
    // the instances are what the engine plays; without a sound device there is no engine here, so they are made as it would
    let reg = yamaar_app::plugins::existing().expect("a registry exists now");
    let mut srcs = yamaar_engine::MemorySources::new();
    srcs.insert("a", yamaar_media::AudioBuffer::new(48000, 2, 48000));
    let set = yamaar_engine::RenderSettings {
        sample_rate: 48000,
        ..Default::default()
    };
    let _live = reg.live_renderer(sh.project().unwrap(), &srcs, &set);
    until(&mut sh, "what is known about them", |sh| {
        sh.app.plugin_traits.len() == 2
    });
    let strip_id = yamaar_model::inserts::standalone_strip_id(sh.project().unwrap(), 3);
    let chain = strip::strip(sh.project().unwrap(), ChannelRef::Insert(3))
        .unwrap()
        .effects
        .clone();
    assert_eq!(
        sh.app.judge_reorder(strip_id, &chain, 0, 1),
        yamaar_model::reorder::Reorder::Prepared
    );

    // the first effect row of the Insert's strip in the Mixer, where a click opens the effect's menu
    let open_menu = |sh: &mut StudioShell| {
        sh.app.studio.open_page = 0;
        sh.pump(Some(Duration::ZERO));
        let k = 3 - sh.app.studio.inserts.first.max(1);
        let x = yamaar_ui::studio::side_w() + (k as f32 + 0.5) * yamaar_ui::mixer::STRIP_W;
        let y = yamaar_ui::studio::mixer_y() + yamaar_ui::mixer::HEADER_H + 7.5;
        click(sh, x - 3.0, y);
        let items = sh.app.insert_menu_items().expect("the effect's menu");
        let later = items.iter().find(|i| i.0 == 4 && i.1 == "Move later");
        later.expect("Move later").2
    };
    let answer = |sh: &mut StudioShell, ok: bool| {
        let (ok_rect, cancel) = sh.app.prompt_buttons().expect("a question is open");
        let r = if ok { ok_rect } else { cancel };
        click(sh, r.x + r.w * 0.5, r.y + r.h * 0.5);
    };

    // (with a sound device the song really plays; without one this only queues a request that nothing takes)
    sh.app.requests.push(yamaar_ui::app::TransportRequest::Play);
    // (a device may take a few seconds before the song moves)
    for _ in 0..1000 {
        sh.pump(Some(Duration::ZERO));
        std::thread::sleep(Duration::from_millis(5));
        if sh.app.studio.header.playing {
            break;
        }
    }
    let played = sh.app.studio.header.playing;
    let _ = reg.take_messages();
    for ok in [false, true] {
        sh.app.studio.header.playing = false;
        let later = open_menu(&mut sh);
        sh.app.studio.header.playing = true;
        click(&mut sh, later.x + later.w * 0.5, later.y + later.h * 0.5);
        assert_eq!(order(&sh), before, "nothing is moved before the answer");
        let (title, text) = sh.app.prompt_question().expect("asked");
        assert!(title.contains("while playing"), "{title}");
        assert!(text.contains("prepared beside the old one"), "{text}");
        answer(&mut sh, ok);
        assert!(sh.app.prompt_question().is_none());
        if !ok {
            assert_eq!(order(&sh), before);
            assert!(!sh.app.reorder_under_way);
        }
    }
    assert_eq!(order(&sh), [before[1], before[0]]);
    let mut prepared = false;
    until(&mut sh, "the change-over", |sh| {
        prepared |= sh.app.studio.status_message.starts_with("Preparing");
        !sh.app.reorder_under_way
    });
    // it says the new order plays only when an engine confirmed it: without a device it claims nothing
    let said = sh.app.studio.status_message.clone();
    assert!(
        said == "The new plug-in order is playing." || said == "Changing the plug-in order...",
        "{said}"
    );
    eprintln!("status after the move: {said}, prepared beside the old order: {prepared}");
    // (a sound device that runs: the change-over is followed to its end)
    if played {
        assert_eq!(said, "The new plug-in order is playing.");
        assert!(prepared, "it was run beside the old order first");
    }
    // Undo and redo are moves too: taken back and made again while the last one may still be preparing, the project
    // has the order asked for last, the status does not stay at "Preparing", and only what plays is said to play.
    let moved = order(&sh);
    for step in 0..6 {
        sh.app.studio.header.playing = played;
        assert!(match step % 2 {
            0 => sh.app.undo(),
            _ => sh.app.redo(),
        });
        assert_eq!(order(&sh), if step % 2 == 0 { &before } else { &moved }[..]);
        sh.pump(Some(Duration::ZERO));
    }
    until(&mut sh, "the last order", |sh| {
        !sh.app.reorder_under_way && !sh.app.studio.status_message.starts_with("Preparing")
    });
    assert_eq!(order(&sh), moved);
    if played {
        // (long enough for any preparation that was still counting to have shown itself again)
        for _ in 0..200 {
            sh.pump(Some(Duration::ZERO));
            std::thread::sleep(Duration::from_millis(5));
            let said = &sh.app.studio.status_message;
            assert!(!said.starts_with("Preparing"), "{said}");
        }
    }
    let _ = std::fs::remove_dir_all(&dir);
}
