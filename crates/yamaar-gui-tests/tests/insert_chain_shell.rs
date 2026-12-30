//! Long insert chains (G06): a channel holds up to 32 inserts like the original (`maxEffectsPerTrack`); the mixer strip shows
//! three rows and scrolls with the mouse wheel (the fader is left alone), the Device and Plugins tabs scroll their lists, every
//! click reaches the insert that is shown, and the chain is saved and loaded complete. AUTOMATED headless tests through
//! the real shell with real mouse and wheel events.

use std::time::Duration;
use yamaar_app::gui::studio_shell::StudioShell;
use yamaar_model::{EffectKind, Project, Track, TrackKind};

const ENTRIES: [(&str, &str); 5] = [
    ("Parametric EQ", "eq"),
    ("Compressor", "compressor"),
    ("Reverb", "reverb"),
    ("Delay", "delay"),
    ("YamAar Tune (automatic pitch correction)", "tune"),
];

fn shell(name: &str) -> StudioShell {
    let dir = std::env::temp_dir().join(format!("yamaar-chain-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let mut sh = StudioShell::headless(1480, 900).expect("a system font");
    let mut p = Project::new("chain", "Chain");
    p.tracks = vec![
        Track::new(1, "Vox", TrackKind::Audio),
        Track::new(2, "Master", TrackKind::Master),
    ];
    let path = dir.join("song.json");
    std::fs::write(&path, yamaar_project::write_project_string(&p)).unwrap();
    sh.load_project(path.to_str().unwrap(), true).unwrap();
    sh.pump(Some(Duration::ZERO));
    sh.app.clear_history();
    sh
}

fn click(sh: &mut StudioShell, at: (f32, f32)) {
    sh.app.mouse_down(at.0, at.1);
    sh.app.mouse_up_at(Some(at));
    sh.pump(Some(Duration::ZERO));
}

fn pick(sh: &mut StudioShell, item: &str) {
    let e = sh
        .app
        .menu_entries()
        .into_iter()
        .find(|e| e.0 == item)
        .unwrap_or_else(|| panic!("no menu entry {item}"));
    assert!(e.1, "{item} is disabled");
    click(sh, (e.2.x + e.2.w / 2.0, e.2.y + e.2.h / 2.0));
}

fn open_add_menu(sh: &mut StudioShell) {
    click(sh, (yamaar_ui::studio::side_w() + 30.0, 150.0));
    sh.app.studio.open_page = 1;
    let zone = yamaar_ui::studio::lower_zone_rect();
    let b = yamaar_ui::device::add_button(zone.w);
    click(sh, (zone.x + b.x + b.w / 2.0, zone.y + b.y + b.h / 2.0));
}

/// Adds `n` inserts through the Device tab's "+ Add Effect" menu, cycling through the five built-in effects.
fn fill(sh: &mut StudioShell, n: usize) -> Vec<&'static str> {
    let mut tags = Vec::new();
    for i in 0..n {
        let (name, tag) = ENTRIES[i % ENTRIES.len()];
        open_add_menu(sh);
        pick(sh, name);
        tags.push(tag);
    }
    sh.app.studio.open_page = 0;
    sh.pump(Some(Duration::ZERO));
    tags
}

fn effects(sh: &mut StudioShell) -> Vec<(i64, EffectKind)> {
    sh.pump(Some(Duration::ZERO));
    sh.project().unwrap().tracks[0]
        .effects
        .iter()
        .map(|e| (e.id, e.kind.clone()))
        .collect()
}

fn strip(sh: &StudioShell) -> yamaar_ui::mixer::StripState {
    yamaar_ui::studio::mixer_strips(&sh.app.studio).0[0].clone()
}

/// Mixer strip insert row `row` (0..3) of the first strip.
fn row_at(row: usize) -> (f32, f32) {
    (
        yamaar_ui::studio::side_w() + 20.0,
        yamaar_ui::studio::mixer_y() + 24.0 + row as f32 * 17.0 + 7.0,
    )
}

#[test]
fn a_chain_of_25_inserts_is_built_saved_and_loaded_complete() {
    let mut sh = shell("build");
    let tags = fill(&mut sh, 25);
    let e = effects(&mut sh);
    assert_eq!(e.len(), 25);
    for (i, (_, k)) in e.iter().enumerate() {
        assert_eq!(k.tag(), tags[i], "insert {i} keeps its place in the chain");
    }
    // saved and loaded again
    let text = yamaar_project::write_project_string(sh.project().unwrap());
    let again: Project = yamaar_project::read_project_str(&text).unwrap();
    assert_eq!(again.tracks[0].effects.len(), 25);
    assert_eq!(
        again.tracks[0]
            .effects
            .iter()
            .map(|e| e.kind.tag().to_string())
            .collect::<Vec<_>>(),
        tags.iter().map(|t| t.to_string()).collect::<Vec<_>>()
    );
    // one Undo step per insert
    assert!(sh.app.undo());
    assert_eq!(effects(&mut sh).len(), 24);
    assert!(sh.app.redo());
    assert_eq!(effects(&mut sh).len(), 25);
}

#[test]
fn a_chain_has_no_fixed_length_and_every_insert_past_the_old_limit_is_one_undo_step() {
    // Campaign 9: the original's 32-effect limit is gone; the chain keeps growing and the menu stays enabled.
    let mut sh = shell("nolimit");
    fill(&mut sh, 40);
    assert_eq!(effects(&mut sh).len(), 40);
    open_add_menu(&mut sh);
    for (name, _) in ENTRIES {
        let e = sh
            .app
            .menu_entries()
            .into_iter()
            .find(|e| e.0 == name)
            .unwrap();
        assert!(e.1, "{name} stays enabled on a long chain");
    }
    click(&mut sh, (5.0, 5.0));
    assert!(sh.app.add_builtin_insert(0, "eq").is_ok());
    assert_eq!(effects(&mut sh).len(), 41);
    assert!(sh.app.undo());
    assert_eq!(effects(&mut sh).len(), 40, "one undo step per insert");
    assert!(sh.app.redo());
    assert_eq!(effects(&mut sh).len(), 41);
}

#[test]
fn the_mixer_strip_shows_three_rows_follows_a_new_insert_and_scrolls_with_the_wheel() {
    let mut sh = shell("strip");
    fill(&mut sh, 10);
    let s = strip(&sh);
    assert_eq!(s.insert_count, 10);
    assert_eq!(s.insert_first, 7, "the strip shows the newest inserts");
    assert!(s.inserts.iter().all(|i| i.is_some()));
    let vol = sh.app.studio.tracks[0].header.volume;
    // the wheel over the rows scrolls them, one row per notch, and does not touch the fader
    let (x, y) = row_at(1);
    assert!(sh.app.wheel(x, y, 0.0, -1.0));
    assert_eq!(strip(&sh).insert_first, 6);
    for _ in 0..20 {
        sh.app.wheel(x, y, 0.0, -1.0);
    }
    assert_eq!(strip(&sh).insert_first, 0, "the top of the chain");
    assert_eq!(strip(&sh).inserts[0].as_deref(), Some("Parametric EQ"));
    assert_eq!(strip(&sh).inserts[1].as_deref(), Some("Compressor"));
    assert_eq!(strip(&sh).inserts[2].as_deref(), Some("Reverb"));
    for _ in 0..20 {
        sh.app.wheel(x, y, 0.0, 1.0);
    }
    assert_eq!(strip(&sh).insert_first, 7, "the end of the chain");
    assert_eq!(sh.app.studio.tracks[0].header.volume, vol);
    // a chain of three or fewer inserts does not scroll
    let mut short = shell("short");
    fill(&mut short, 3);
    assert_eq!(strip(&short).insert_first, 0);
    assert!(!short.app.wheel(x, y, 0.0, 1.0) || strip(&short).insert_first == 0);
}

#[test]
fn a_click_on_a_scrolled_strip_row_reaches_that_insert() {
    let mut sh = shell("strip-click");
    fill(&mut sh, 10);
    let before = effects(&mut sh);
    // scroll so that row 1 shows insert 4 (first = 3), then remove it through the strip's menu
    let (x, y) = row_at(1);
    while strip(&sh).insert_first > 3 {
        sh.app.wheel(x, y, 0.0, -1.0);
    }
    assert_eq!(strip(&sh).insert_first, 3);
    assert!(sh.app.context_click(x, y));
    pick(&mut sh, "Remove");
    let after = effects(&mut sh);
    assert_eq!(after.len(), 9);
    let mut want = before.clone();
    want.remove(4);
    assert_eq!(
        after, want,
        "exactly the insert that was shown on that row is gone"
    );
    // bypass of the first visible row after scrolling to the top
    let (x0, y0) = row_at(0);
    for _ in 0..20 {
        sh.app.wheel(x0, y0, 0.0, -1.0);
    }
    assert!(sh.app.context_click(x0, y0));
    pick(&mut sh, "Bypass");
    sh.pump(Some(Duration::ZERO));
    let p = sh.project().unwrap();
    assert!(p.tracks[0].effects[0].bypassed);
    assert!(p.tracks[0].effects[1..].iter().all(|e| !e.bypassed));
}

#[test]
fn the_device_tab_scrolls_and_its_buttons_reach_the_row_that_is_shown() {
    let mut sh = shell("device");
    fill(&mut sh, 12);
    sh.app.studio.open_page = 1;
    let zone = yamaar_ui::studio::lower_zone_rect();
    let flags = vec![false; 12];
    assert!(
        yamaar_ui::device::max_scroll(zone.h, &flags) > 0.0,
        "12 rows do not fit"
    );
    // the newest insert is shown (revealed when it was added)
    let at = sh.app.studio.device_scroll_for(zone.h, &flags);
    assert!(at > 0.0);
    // wheel back to the top, then forward again
    let (wx, wy) = (zone.x + 200.0, zone.y + 150.0);
    for _ in 0..30 {
        sh.app.wheel(wx, wy, 0.0, -1.0);
    }
    assert_eq!(sh.app.studio.device_scroll_for(zone.h, &flags), 0.0);
    // remove the third row through its own button
    let before = effects(&mut sh);
    let g = yamaar_ui::device::row_rects_at(zone.w, &flags, 0.0)[2];
    click(
        &mut sh,
        (zone.x + g.remove.x + 12.0, zone.y + g.remove.y + 12.0),
    );
    let after = effects(&mut sh);
    let mut want = before.clone();
    want.remove(2);
    assert_eq!(after, want);
    // scrolled to the bottom: a click on the last row's button reaches the last insert
    for _ in 0..30 {
        sh.app.wheel(wx, wy, 0.0, 1.0);
    }
    let flags = vec![false; 11];
    let scroll = sh.app.studio.device_scroll_for(zone.h, &flags);
    assert!(scroll > 0.0);
    let g = yamaar_ui::device::row_rects_at(zone.w, &flags, scroll)[10];
    let before = effects(&mut sh);
    click(
        &mut sh,
        (zone.x + g.remove.x + 12.0, zone.y + g.remove.y + 12.0),
    );
    let after = effects(&mut sh);
    assert_eq!(after, before[..10].to_vec());
}

#[test]
fn the_plugins_tab_list_scrolls_and_its_cards_reach_the_right_insert() {
    let mut sh = shell("plugins");
    fill(&mut sh, 9);
    sh.app.studio.open_page = 3;
    let zone = yamaar_ui::studio::lower_zone_rect();
    assert!(yamaar_ui::plugins::max_chain_scroll(zone.h, 9) > 0.0);
    // the newest insert is shown and selected
    assert_eq!(sh.app.studio.plugin_sel, 8);
    let scroll = sh.app.studio.chain_scroll_for(zone.h, 9);
    assert!(scroll > 0.0);
    let g = yamaar_ui::plugins::card_rects_at(9, scroll)[8];
    assert!(
        g.card.y >= yamaar_ui::plugins::LIST_TOP && g.card.bottom() <= zone.h,
        "{:?}",
        g.card
    );
    // power of the last card switches that insert off
    click(
        &mut sh,
        (zone.x + g.power.x + 12.0, zone.y + g.power.y + 11.0),
    );
    sh.pump(Some(Duration::ZERO));
    let p = sh.project().unwrap();
    assert!(p.tracks[0].effects[..8].iter().all(|e| e.enabled));
    assert!(!p.tracks[0].effects[8].enabled);
    // wheel to the top and select the first card
    let (wx, wy) = (zone.x + 100.0, zone.y + 150.0);
    for _ in 0..30 {
        sh.app.wheel(wx, wy, 0.0, -1.0);
    }
    assert_eq!(sh.app.studio.chain_scroll_for(zone.h, 9), 0.0);
    let g = yamaar_ui::plugins::card_rects_at(9, 0.0)[0];
    click(
        &mut sh,
        (zone.x + g.card.x + 90.0, zone.y + g.card.y + 20.0),
    );
    assert_eq!(sh.app.studio.plugin_sel, 0);
}

#[test]
fn tune_is_added_in_the_interface_edited_rendered_saved_and_loaded() {
    use yamaar_engine::{render_project, MemorySources, RenderSettings};
    use yamaar_fxparams::tune as t;
    use yamaar_model::Clip;
    use yamaar_ui::tuneeditor::tune_layout;
    const FS: u32 = 48000;
    let mut sh = shell("tune");
    open_add_menu(&mut sh);
    pick(&mut sh, "YamAar Tune (automatic pitch correction)");
    assert_eq!(effects(&mut sh).len(), 1);
    assert_eq!(effects(&mut sh)[0].1, EffectKind::Tune);
    // open the editor (Plugins tab) and choose "Hard Tune"
    sh.app.studio.open_page = 3;
    sh.pump(Some(Duration::ZERO));
    let zone = yamaar_ui::studio::lower_zone_rect();
    let lay = tune_layout(yamaar_ui::plugins::editor_rect(zone.w, zone.h));
    let m = lay.modes[2];
    click(
        &mut sh,
        (zone.x + m.x + m.w / 2.0, zone.y + m.y + m.h / 2.0),
    );
    let prm: Vec<f32> = sh.project().unwrap().tracks[0].effects[0]
        .params
        .iter()
        .map(|v| *v as f32)
        .collect();
    assert_eq!(t::param_value(t::MODE, prm[t::MODE]) as usize, 2);
    assert_eq!(t::param_value(t::SPEED, prm[t::SPEED]), 0.0);
    // save, load, and render a 450 Hz voice through the project that came out of the interface
    let text = yamaar_project::write_project_string(sh.project().unwrap());
    let mut back = yamaar_project::read_project_str(&text).unwrap();
    assert_eq!(back.tracks[0].effects[0].kind, EffectKind::Tune);
    assert_eq!(back.tracks[0].effects[0].params.len(), t::COUNT);
    back.settings.bpm = 120.0;
    back.clips.push(Clip::new_audio(1, 1, "v", 0.0, 4.0));
    let mut ph = 0.0f64;
    let voice: Vec<f32> = (0..2 * FS as usize)
        .map(|_| {
            ph += std::f64::consts::TAU * 450.0 / FS as f64;
            ((1..=6)
                .map(|h| (ph * h as f64).sin() / h as f64)
                .sum::<f64>()
                * 0.3) as f32
        })
        .collect();
    let mut src = MemorySources::new();
    src.insert(
        "v",
        yamaar_media::AudioBuffer {
            sample_rate: FS,
            channels: vec![voice],
        },
    );
    let out = render_project(
        &back,
        &src,
        &RenderSettings {
            sample_rate: FS,
            tail_seconds: 0.0,
            ..Default::default()
        },
    )
    .audio
    .channels[0]
        .clone();
    let x = &out[out.len() - 20000..];
    let mut c = Vec::new();
    for i in 1..x.len() {
        if x[i - 1] < 0.0 && x[i] >= 0.0 {
            c.push(i as f64 - x[i] as f64 / (x[i] - x[i - 1]) as f64);
        }
    }
    let f = (c.len() - 1) as f64 * FS as f64 / (c[c.len() - 1] - c[0]);
    assert!(
        (f / 440.0 - 1.0).abs() < 0.006,
        "pitch-corrected to A4: {f}"
    );
}
