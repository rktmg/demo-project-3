//! Layout lock, part 1: every control keeps its place, its size, its order and its click area.
//!
//! The interface gets a new look later. This file holds the layout still while colours, corners, borders, type and icons
//! change: the places are read from the layout and hit-testing code of the application, never from colours, and are compared
//! with the recorded ones in `crates/yamaar-gui-tests/layout/`. Part 2 (`layout_lock_text.rs`) does the same for every
//! label that is drawn.
//!
//! * **Controls.** The pointer is moved over the whole window in steps of `STEP`; at each point the application says which
//!   control is there (its tooltip target: a name, a number and the rectangle its click uses). A control that moved, was
//!   resized, renumbered, added or removed changes the list.
//! * **Regions.** Panels, bars, rows, clips, notes, form rows and effect controls from the public layout functions.
//! * **Edges and hover.** What is painted is checked too: a panel's edge is where the layout says, and a control answers the
//!   pointer by repainting its own rectangle.
//!
//! * **Icons.** The square of every icon, as it is handed to the painter, and the weighted middle of the pixels on small
//!   controls: a move of one pixel is found.
//!
//! After a change of the layout that the owner has approved: `YAMAAR_UPDATE_LAYOUT=1 cargo test -p yamaar-gui-tests --test
//! layout_lock --test layout_lock_text`, then review the diff of `crates/yamaar-gui-tests/layout/`. A change of the look
//! alone must pass without this.
#[path = "support/layout_scenes.rs"]
mod layout_scenes;

use layout_scenes::*;
use std::collections::BTreeSet;
use std::fmt::Write as _;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Mutex;
use yamaar_app::gui::studio_shell::StudioShell;
use yamaar_gfx::Rect;
use yamaar_ui::app::{Screen, StudioApp};
use yamaar_ui::sidebar::Page;
use yamaar_ui::studio;

/// The distance between the points. The smallest control is 4 px high (the edge that resizes a track), so none falls between
/// two rows.
const STEP: f32 = 4.0;

fn scene(name: &str) -> &'static Scene {
    SCENES
        .iter()
        .find(|s| s.name == name)
        .unwrap_or_else(|| panic!("no scene {name}"))
}

/// The control the application reports at a point, whether or not it lies under another one's rectangle elsewhere.
fn control_at(app: &mut StudioApp, x: f32, y: f32) -> Option<(String, u32, Rect)> {
    app.mouse_move(x, y);
    app.tick(1.0);
    let t = app.tooltip_shown()?.target;
    Some((t.key.id.to_string(), t.key.index, t.area))
}

fn scan(app: &mut StudioApp, w: f32, h: f32) -> Boxes {
    let mut out = Boxes::new();
    // on the large windows the points of a row are further apart; the narrowest button is 15 px wide
    let across = if w > 1500.0 { 3.0 * STEP } else { STEP };
    let mut y = 1.0;
    while y < h {
        let mut x = 1.0;
        while x < w {
            if let Some((id, index, r)) = control_at(app, x, y) {
                let v = out.entry((id, index)).or_default();
                if !v.contains(&r) {
                    v.push(r);
                }
            }
            x += across;
        }
        y += STEP;
    }
    app.tip_leave();
    out
}

fn add(out: &mut Boxes, name: &str, index: usize, r: Rect) {
    out.entry((format!("region.{name}"), index as u32))
        .or_default()
        .push(r);
}

/// The panels and everything in them that has no tooltip, from the functions that drawing and hit-testing share.
fn regions(sh: &StudioShell) -> Boxes {
    let mut out = Boxes::new();
    let o = &mut out;
    let app = &sh.app;
    let st = &app.studio;
    let (w, h) = studio::viewport();
    add(o, "window", 0, Rect::new(0.0, 0.0, w, h));
    if matches!(app.screen, Screen::Dashboard) {
        for (i, c) in yamaar_ui::dashboard::controls(&app.dashboard)
            .iter()
            .enumerate()
        {
            add(o, "dashboard.control", i, c.rect);
        }
        for i in 0..11 {
            add(
                o,
                "dashboard.nav",
                i,
                yamaar_ui::dashboard::nav_slot_rect(i),
            );
        }
        return out;
    }
    let side = studio::side_w();
    let head = yamaar_ui::palette::dim::HEADER_H as f32;
    let foot = yamaar_ui::palette::dim::FOOTER as f32;
    add(o, "header", 0, Rect::new(0.0, 0.0, w, head));
    add(o, "side", 0, Rect::new(0.0, head, side, h - head - foot));
    add(o, "footer", 0, Rect::new(0.0, h - foot, w, foot));
    add(o, "clip_bar", 0, studio::clip_bar_rect());
    add(
        o,
        "editor_tabs",
        0,
        Rect::new(side, studio::tab_y(), w - side, studio::strip_h()),
    );
    if !st.panel.hidden {
        for (i, x) in st.lower_xs().into_iter().enumerate() {
            let x = x - studio::tab_strip_offset_x();
            let tab = yamaar_ui::editorbar::LOWER_TABS[i];
            add(
                o,
                "editor_tab",
                i,
                Rect::new(x, studio::tab_y(), tab.3, 30.0),
            );
        }
    }
    let zone = studio::lower_zone_rect();
    add(o, "editor", 0, zone);
    let n = studio::nav_geometry();
    add(o, "scroll.vertical", 0, n.vbar);
    add(o, "scroll.horizontal", 0, n.hbar);
    for (i, r) in studio::arrangement_rows(st).iter().enumerate() {
        add(
            o,
            "track_row",
            i,
            Rect::new(side, n.vbar.y + r.y, 224.0, r.height),
        );
        add(
            o,
            "track_header",
            i,
            Rect::new(side, n.vbar.y + r.y, 224.0, r.base_h),
        );
    }
    for i in 0..st.clips.len() {
        if let Some(r) = app.clip_window_rect(i) {
            add(o, "clip", i, r);
        }
    }
    if st.notes.open {
        let g = app.notes_geometry();
        let parts = [
            g.panel, g.splitter, g.header, g.close, g.redo, g.undo, g.info, g.status, g.editor,
        ];
        for (i, r) in parts.into_iter().enumerate() {
            add(o, "notes", i, r);
        }
    }
    let side_area = Rect::new(0.0, head, side - 5.0, h - head - foot);
    if !studio::side_collapsed() {
        match st.sidebar_page {
            Page::Setting => {
                let l = yamaar_ui::settings::compute_layout(side_area, &st.settings);
                for (i, p) in l.items.iter().enumerate() {
                    add(o, "settings.item", i, p.rect);
                }
            }
            Page::Browser => {
                let l = yamaar_ui::browser::BrowserLayout::for_state(side_area, &st.browser);
                let p = yamaar_ui::browser::player_compact(l.player);
                let parts = [l.player, p.header, p.play, p.stop, p.looping, p.volume];
                for (i, r) in parts.into_iter().enumerate() {
                    add(o, "browser.player", i, r);
                }
            }
            _ => {}
        }
    }
    if app.render_open() {
        let window = yamaar_ui::render_page::layout::window_rect(w, h);
        add(o, "render.window", 0, window);
        let l = yamaar_ui::render_page::compute_layout(window, &st.render);
        for (i, p) in l.items.iter().enumerate() {
            add(o, "render.item", i, p.rect);
        }
    }
    if let Some((l, _)) = app.sends_panel_view() {
        add(o, "sends.panel", 0, l.panel);
        for (i, r) in l.rows.iter().enumerate() {
            let parts = [r.on, r.name, r.level, r.db, r.pre, r.mute, r.remove];
            for part in parts {
                add(o, "sends.row", i, part);
            }
        }
        if let Some(r) = l.add {
            add(o, "sends.add", 0, r);
        }
    }
    if let Some(g) = app.mixer_graph_layout() {
        for (i, n) in g.nodes.iter().enumerate() {
            add(o, "graph.node", i, n.rect);
        }
    }
    // the functions of the editors count from the editor's own corner
    let at = |r: Rect| Rect::new(r.x + zone.x, r.y + zone.y, r.w, r.h);
    match st.open_page {
        _ if st.panel.hidden => {}
        2 => {
            let g = yamaar_ui::pianoroll::editor_geometry(zone);
            add(o, "piano.toolbar", 0, g.toolbar);
            add(o, "piano.grid", 0, g.grid);
            add(o, "piano.keyboard", 0, g.keyboard);
            add(
                o,
                "piano.lane_header",
                0,
                yamaar_ui::pianoroll::lane_header_rect(zone),
            );
            for i in 0.. {
                let Some(r) = app.note_window_rect(i) else {
                    break;
                };
                add(o, "piano.note", i, r);
            }
        }
        3 => effect_regions(o, st, zone),
        4 => {
            let inspector = st.audioed.inspector_shown;
            add(
                o,
                "audio.wave",
                0,
                at(yamaar_ui::audioeditor::wave_rect(zone.w, zone.h, inspector)),
            );
            add(
                o,
                "audio.overview",
                0,
                at(yamaar_ui::audioeditor::overview_rect(
                    zone.w, zone.h, inspector,
                )),
            );
        }
        5 => {
            let lane = yamaar_ui::beatstation::lane_area(zone.w, zone.h);
            add(o, "rack.lane", 0, at(lane));
        }
        _ => {}
    }
    out
}

/// The cards of the chain and the controls of the open effect.
fn effect_regions(o: &mut Boxes, st: &studio::StudioState, zone: Rect) {
    let Some(track) = st.tracks.iter().find(|t| t.header.selected) else {
        return;
    };
    let mut editor = yamaar_ui::plugins::editor_rect(zone.w, zone.h);
    editor.x += zone.x;
    editor.y += zone.y;
    add(o, "plugins.editor", 0, editor);
    let Some(tag) = track.lane.inserts.get(st.plugin_sel) else {
        return;
    };
    let tag: &str = tag.as_ref();
    if tag == "tune" {
        let t = yamaar_ui::tuneeditor::tune_layout(editor);
        let mut parts = vec![
            t.header,
            t.preset,
            t.reset,
            t.low_latency,
            t.in_gain,
            t.out_gain,
            t.in_meter,
            t.out_meter,
            t.key,
            t.scale,
            t.keyboard,
            t.dial,
            t.preserve,
        ];
        parts.extend(t.modes);
        parts.extend(t.chips);
        parts.extend(t.knobs);
        parts.extend((0..12).map(|k| yamaar_ui::tuneeditor::key_rect(t.keyboard, k)));
        for (i, r) in parts.into_iter().enumerate() {
            add(o, "tune", i, r);
        }
        return;
    }
    let l = yamaar_ui::fxeditor::editor_layout(editor, tag, 0);
    for (i, r) in [l.display, l.knob_area, l.graph, l.meters, l.sync_button]
        .into_iter()
        .enumerate()
    {
        add(o, "effect", i, r);
    }
    for (param, r) in l.knobs {
        add(o, "effect.knob", param, r);
    }
    if tag == "eq" {
        for (i, r) in l.band_buttons.into_iter().enumerate() {
            add(o, "effect.band", i, r);
        }
    }
}

fn layout_of(sh: &mut StudioShell) -> Boxes {
    let (w, h) = studio::viewport();
    let mut b = scan(&mut sh.app, w, h);
    b.extend(regions(sh));
    b
}

/// Runs `job` for each item on every processor, each on a thread of its own state (the layout is per thread).
fn in_parallel<T: Sync>(items: &[T], job: impl Fn(&T) + Sync) {
    let next = AtomicUsize::new(0);
    let n = std::thread::available_parallelism().map_or(2, |n| n.get());
    std::thread::scope(|s| {
        for _ in 0..n.min(items.len()) {
            s.spawn(|| {
                while let Some(i) = items.get(next.fetch_add(1, Ordering::Relaxed)) {
                    job(i);
                }
            });
        }
    });
}

fn no_font() {
    eprintln!("SKIP layout lock: no system font");
}

#[test]
fn every_control_keeps_its_place_at_every_window_size() {
    let got = Mutex::new(Record::new());
    let count = AtomicUsize::new(0);
    in_parallel(SCENES, |s| {
        for &(w, h) in s.sizes() {
            let Some(mut sh) = s.shell(w, h, 1.0) else {
                return no_font();
            };
            let b = layout_of(&mut sh);
            count.fetch_add(b.values().map(Vec::len).sum(), Ordering::Relaxed);
            let key = format!("{} {w}x{h}", s.name);
            got.lock().unwrap().insert(key, b);
        }
    });
    println!(
        "{} screens, {} control and region boxes compared",
        SCENES.len(),
        count.into_inner()
    );
    let got = got.into_inner().unwrap();
    if !got.is_empty() {
        report("controls", &compare("controls", &got, 0.0));
    }
}

/// The editor in a window of its own, for every editor, from its smallest size to a large one.
#[test]
fn the_detached_editor_keeps_its_layout() {
    let got = Mutex::new(Record::new());
    let pages = [0usize, 1, 2, 3, 4, 5];
    in_parallel(&pages, |&page| {
        for (w, h) in [(480.0, 200.0), (900.0, 420.0), (1400.0, 820.0)] {
            let screen = [
                "studio-mixer",
                "studio-device",
                "studio-midi-editor",
                "studio-plugins",
                "studio-audio-editor",
                "studio-beat-station",
            ][page];
            let Some(mut sh) = scene(screen).shell(1480, 900, 1.0) else {
                return no_font();
            };
            sh.app.studio.panel.floating = true;
            let _view = studio::FloatingView::enter(w, h);
            let mut b = scan(&mut sh.app, w, h);
            for (i, x) in sh.app.studio.lower_xs().into_iter().enumerate() {
                let x = x - studio::tab_strip_offset_x();
                let tab = yamaar_ui::editorbar::LOWER_TABS[i];
                let r = Rect::new(x, studio::tab_y(), tab.3, 30.0);
                add(&mut b, "editor_tab", i, r);
            }
            add(&mut b, "editor", 0, studio::lower_zone_rect());
            let key = format!("detached {screen} {w}x{h}");
            got.lock().unwrap().insert(key, b);
        }
    });
    let got = got.into_inner().unwrap();
    if !got.is_empty() {
        report("detached editor", &compare("detached", &got, 0.0));
    }
}

/// The look must not reach into the layout: every theme, high contrast and every display scale give the same places.
#[test]
fn themes_and_display_scales_do_not_move_anything() {
    let problems = Mutex::new(Vec::new());
    let scenes = ["studio-mixer", "project-beat-station", "dashboard-home"];
    in_parallel(&scenes, |name| {
        let open = |dpi| scene(name).shell(1480, 900, dpi);
        let Some(mut sh) = open(1.0) else {
            return no_font();
        };
        let want = layout_of(&mut sh);
        let compare = |what: String, sh: &mut StudioShell| {
            sh.render();
            let got = layout_of(sh);
            problems.lock().unwrap().extend(
                differences(&want, &got, 0.02)
                    .into_iter()
                    .map(|d| format!("{name}, {what}: {d}")),
            );
        };
        for preset in 0..yamaar_ui::palette::PRESET_COUNT {
            sh.app.theme.set_preset(preset);
            compare(format!("theme {preset}"), &mut sh);
        }
        let text = include_str!("../../../themes/Graphite Pro.yamtheme");
        let graphite = yamaar_app::theme_file::parse_theme(text, "Graphite Pro.yamtheme").unwrap();
        sh.app.apply_theme_file(&graphite);
        compare("Graphite Pro from its file".into(), &mut sh);
        sh.app.theme.set_preset(0);
        compare("back to the first theme".into(), &mut sh);
        sh.app.theme.set_high_contrast(true);
        compare("high contrast".into(), &mut sh);
        for dpi in [1.25, 1.5, 2.0] {
            compare(format!("scale {dpi}"), &mut open(dpi).unwrap());
        }
    });
    report("themes and scales", &problems.into_inner().unwrap());
}

/// The order of the bars, written out so that it can be read here.
#[test]
fn bars_keep_their_order() {
    let Some(mut sh) = scene("studio-mixer").shell(1480, 900, 1.0) else {
        return no_font();
    };
    let boxes = layout_of(&mut sh);
    let order = |prefix: &str, down: bool| {
        let mut v: Vec<(f32, String)> = Vec::new();
        for ((id, index), r) in &boxes {
            if let Some(name) = id.strip_prefix(prefix) {
                let one = boxes.keys().filter(|k| k.0 == *id).count() == 1;
                let name = if one {
                    name.to_string()
                } else {
                    format!("{name}{index}")
                };
                v.push((if down { r[0].y } else { r[0].x }, name));
            }
        }
        v.sort_by(|a, b| a.0.total_cmp(&b.0));
        let names: Vec<String> = v.into_iter().map(|v| v.1).collect();
        names.join(" ")
    };
    assert_eq!(
        order("header.", false),
        "open save undo redo start play pause stop record bpm signature position time loop metronome follow read write \
         meter render notes"
    );
    assert_eq!(
        order("toolbar.", false),
        "add0 add1 add2 add3 add4 tool0 tool1 tool2 tool3 tool4 action0 action1 action2 editor0 editor1 editor2 editor3 \
         editor4 editor5"
    );
    assert_eq!(
        order("clipbar.", false),
        "field0 field1 field2 snap insert editor"
    );
    assert_eq!(order("region.editor_tab", false), "0 s 1 2 3 4 5");
    assert_eq!(order("zone.", false), "tab full detach hide");
    assert_eq!(order("rail", true), "0 1 2 3 4 5 6 7");
    // which picture is on which button of the toolbar
    let pictures = [
        &yamaar_ui::toolbar::ADD_BUTTONS[..],
        &yamaar_ui::toolbar::TOOL_BUTTONS[..],
        &yamaar_ui::toolbar::ACTION_BUTTONS[..],
    ];
    assert_eq!(
        pictures.map(|b| b
            .iter()
            .map(|b| format!("{:?}", b.0))
            .collect::<Vec<_>>()
            .join(" ")),
        [
            "AddAudio AddMidi AddFolder Minimize Expand",
            "Pointer Lasso Range Stretch Knife",
            "Trash Reverse Automation"
        ]
    );
    let tabs: Vec<&str> = yamaar_ui::editorbar::LOWER_TABS
        .iter()
        .map(|t| t.0)
        .collect();
    assert_eq!(
        tabs,
        [
            "Mixer",
            "Device",
            "MIDI Editor",
            "Plugins",
            "Audio Editor",
            "Beat Station"
        ]
    );
}

type Flag = fn(&StudioApp) -> bool;

/// Clicks land where they did: every corner of a control's rectangle works, and just outside of it does nothing to it.
#[test]
fn clicks_work_to_the_edges_of_the_recorded_boxes() {
    let flags: &[(&str, u32, Flag)] = &[
        ("header.loop", 0, |a| a.studio.header.loop_on),
        ("header.metronome", 0, |a| a.studio.header.metronome_on),
        ("header.follow", 0, |a| a.studio.header.follow_on),
        ("header.read", 0, |a| a.studio.header.auto_read),
        ("track.mute", 1, |a| a.studio.tracks[1].header.mute),
        ("track.solo", 2, |a| a.studio.tracks[2].header.solo),
        ("mixer.mute", 3, |a| a.studio.tracks[3].header.mute),
        ("mixer.solo", 1, |a| a.studio.tracks[1].header.solo),
    ];
    let sizes = [(1000, 640, 1.0), (1480, 900, 1.5), (1920, 1080, 1.0)];
    in_parallel(&sizes, |&(w, h, dpi)| {
        let Some(mut sh) = scene("studio-mixer").shell(w, h, dpi) else {
            return no_font();
        };
        let boxes = layout_of(&mut sh);
        for (id, index, on) in flags {
            let Some(r) = boxes.get(&(id.to_string(), *index)).map(|v| v[0]) else {
                assert!(w < 1480, "{id} {index} is missing at {w}x{h}");
                continue;
            };
            let mut click = |x: f32, y: f32| {
                let before = on(&sh.app);
                let (px, py) = sh.to_device(x, y);
                let (px, py) = (px as f32, py as f32);
                sh.pointer_move(px, py);
                sh.pointer_down(px, py);
                sh.pointer_up(px, py);
                on(&sh.app) != before
            };
            let (l, t, r, b) = (r.x, r.y, r.right(), r.bottom());
            let (mx, my) = ((l + r) * 0.5, (t + b) * 0.5);
            for (x, y) in [
                (mx, my),
                (l + 1.0, t + 1.0),
                (r - 1.5, t + 1.0),
                (l + 1.0, b - 1.5),
                (r - 1.5, b - 1.5),
            ] {
                assert!(click(x, y), "{id} {index} at {w}x{h}: no answer at {x},{y}");
            }
            for (x, y) in [(l - 1.0, my), (r + 1.0, my), (mx, t - 1.0), (mx, b + 1.0)] {
                assert!(
                    !click(x, y),
                    "{id} {index} at {w}x{h}: answers outside its box at {x},{y}"
                );
            }
        }
    });
}

/// The buttons of the mixer strips and the three dots of a track answer in exactly the pixels of their recorded boxes: the
/// first and the last pixel of each side work, the next one outside does not. The dots have a click area of their own in the
/// code, beside the one that the pointer's tip uses. The same buttons lie under the open Render window, where they cannot be
/// seen or clicked.
#[test]
fn strip_buttons_and_track_menus_answer_in_exactly_their_box() {
    let Some(mut sh) = scene("studio-mixer").shell(1480, 900, 1.0) else {
        return no_font();
    };
    let boxes = layout_of(&mut sh);
    let mut tried = 0;
    for ((id, index), rects) in &boxes {
        let i = *index as usize;
        let state = |sh: &StudioShell| {
            let app = &sh.app;
            let h = &app.studio.tracks[i].header;
            match id.as_str() {
                "mixer.mute" => h.mute,
                "mixer.solo" => h.solo,
                "mixer.arm" => h.armed,
                _ => !app.popup_entries().is_empty(),
            }
        };
        if !["mixer.mute", "mixer.solo", "mixer.arm", "track.menu"].contains(&id.as_str()) {
            continue;
        }
        for r in rects {
            let (l, t, right, bottom) = (r.x, r.y, r.right(), r.bottom());
            let (mx, my) = ((l + r.w * 0.5).floor(), (t + r.h * 0.5).floor());
            let points = [
                (mx, my, true),
                (l, my, true),
                (right - 1.0, my, true),
                (mx, t, true),
                (mx, bottom - 1.0, true),
                (l - 1.0, my, false),
                (right, my, false),
                (mx, t - 1.0, false),
                (mx, bottom, false),
            ];
            for (x, y, inside) in points {
                let before = state(&sh);
                let (px, py) = sh.to_device(x, y);
                let (px, py) = (px as f32, py as f32);
                sh.pointer_move(px, py);
                sh.pointer_down(px, py);
                sh.pointer_up(px, py);
                let answered = state(&sh) != before;
                // an open menu would take the next click
                sh.app.key(yamaar_ui::app::AppKey::Escape);
                assert_eq!(
                    answered,
                    inside,
                    "{id} {index} at {}: the click at {x},{y}",
                    show(r)
                );
                tried += 1;
            }
        }
    }
    println!("{tried} clicks at the edges of buttons");
}

/// The part of the window (in layout points) where two frames differ, inside `within`.
fn changed(sh: &StudioShell, a: &[u32], b: &[u32], within: Rect) -> Option<Rect> {
    let (w, h) = sh.canvas.device_size();
    let s = sh.layout().scale;
    // the menu bar, when there is one, is above the workspace
    let bar = sh.to_device(0.0, 0.0).1 as f32 / s;
    let (x0, y0) = sh.to_device(within.x, within.y);
    let (x1, y1) = sh.to_device(within.right(), within.bottom());
    let (mut l, mut t, mut r, mut btm) = (usize::MAX, usize::MAX, 0, 0);
    for y in y0.max(0) as usize..(y1.max(0) as usize).min(h as usize) {
        for x in x0.max(0) as usize..(x1.max(0) as usize).min(w as usize) {
            let i = y * w as usize + x;
            if a[i] != b[i] {
                (l, t, r, btm) = (l.min(x), t.min(y), r.max(x + 1), btm.max(y + 1));
            }
        }
    }
    (l < r).then(|| {
        Rect::new(
            l as f32 / s,
            t as f32 / s - bar,
            (r - l) as f32 / s,
            (btm - t) as f32 / s,
        )
    })
}

fn union(a: Rect, b: Rect) -> Rect {
    let (x, y) = (a.x.min(b.x), a.y.min(b.y));
    let (r, t) = (a.right().max(b.right()), a.bottom().max(b.bottom()));
    Rect::new(x, y, r - x, t - y)
}

fn inside(a: Rect, b: Rect, margin: f32) -> bool {
    a.x >= b.x - margin
        && a.y >= b.y - margin
        && a.right() <= b.right() + margin
        && a.bottom() <= b.bottom() + margin
}

/// A control is drawn where it is clicked: with the pointer over it only its own rectangle is painted differently.
#[test]
fn controls_are_painted_where_they_are_clicked() {
    let problems = Mutex::new(Vec::new());
    let seen = Mutex::new(BTreeSet::new());
    let answers = Mutex::new(BTreeSet::new());
    let mut jobs: Vec<(&Scene, u32, u32)> = SCENES.iter().map(|s| (s, 1480, 900)).collect();
    jobs.push((scene("studio-mixer"), 1000, 640));
    jobs.push((scene("studio-mixer"), 1920, 1080));
    in_parallel(&jobs, |&(s, w, h)| {
        let Some(mut sh) = s.shell(w, h, 1.0) else {
            return no_font();
        };
        // a small window shows a larger layout, scaled down
        let (vw, vh) = studio::viewport();
        let boxes = scan(&mut sh.app, vw, vh);
        sh.app.mouse_move(-10.0, -10.0);
        sh.render();
        let base = sh.canvas.pixels().to_vec();
        let all = Rect::new(0.0, 0.0, vw, vh);
        for ((id, index), rects) in &boxes {
            for r in rects {
                // the same control of an earlier screen is not drawn again
                if !seen
                    .lock()
                    .unwrap()
                    .insert(format!("{id} {index} {}", show(r)))
                {
                    continue;
                }
                let c = r.center();
                let there = control_at(&mut sh.app, c.x, c.y);
                sh.app.tip_leave();
                // under another control there
                if there != Some((id.clone(), *index, *r)) {
                    continue;
                }
                sh.app.mouse_move(c.x, c.y);
                sh.render();
                if let Some(d) = changed(&sh, &base, sh.canvas.pixels(), all) {
                    answers.lock().unwrap().insert(id.clone());
                    // a card lights up around its button
                    // (and the text cursor of the Notes blinks)
                    let cursor = d.w <= 2.0 && d.h <= 20.0;
                    let card = inside(*r, d, 0.0) && d.w <= 300.0 && d.h <= 300.0;
                    if !inside(d, *r, 2.0) && !card && !cursor {
                        problems.lock().unwrap().push(format!(
                            "{} {w}x{h}: {id} {index} is at {} but {} is repainted",
                            s.name,
                            show(r),
                            show(&d)
                        ));
                    }
                }
            }
        }
    });
    let answers = answers.into_inner().unwrap();
    println!("controls that answer the pointer: {answers:?}");
    report("painted controls", &problems.into_inner().unwrap());
}

/// Knobs, faders and level meters have no button shape to light up: their value is changed and the part of the window that
/// is painted differently is their place. A new drawing of the knob may differ from the recorded box by a few pixels, so
/// this compares the box with a margin.
#[test]
fn knobs_faders_and_meters_are_painted_in_their_place() {
    const MARGIN: f32 = 3.0;
    // the strips show the value beside the knob, as text
    if yamaar_ui::lcd::UiFonts::load().is_some_and(|f| !recorded_font(&f)) {
        eprintln!("SKIP painted parts: not the font they were recorded with");
        return;
    }
    let mut jobs = Vec::new();
    for name in ["studio-mixer", "all-inserts-mixer"] {
        for (w, h) in [(1000, 640), (1480, 900), (1920, 1080)] {
            jobs.push((name, w, h));
        }
    }
    let all = Mutex::new(Record::new());
    in_parallel(&jobs, |&(name, w, h)| {
        let Some(mut sh) = scene(name).shell(w, h, 1.0) else {
            return no_font();
        };
        sh.render();
        let base = sh.canvas.pixels().to_vec();
        let (side, tabs) = (studio::side_w(), studio::tab_y());
        let headers = Rect::new(side, 144.0, 224.0, tabs - 144.0);
        let strips = studio::lower_zone_rect();
        let mut got = Boxes::new();
        type Change = fn(&mut yamaar_ui::tracklist::TrackHeaderState);
        // a value is shown at both of its ends, a switch in its other state
        let changes: [(&str, &[Change]); 4] = [
            ("volume", &[|t| t.volume = 0.0, |t| t.volume = 1.25]),
            ("pan", &[|t| t.pan = -1.0, |t| t.pan = 1.0]),
            ("mute", &[|t| t.mute = !t.mute]),
            ("solo", &[|t| t.solo = !t.solo]),
        ];
        for i in 0..sh.app.studio.tracks.len() {
            for (what, states) in changes {
                for change in states {
                    let kept = sh.app.studio.tracks[i].header.clone();
                    change(&mut sh.app.studio.tracks[i].header);
                    sh.render();
                    sh.app.studio.tracks[i].header = kept;
                    for (place, within) in [("header", headers), ("strip", strips)] {
                        let Some(r) = changed(&sh, &base, sh.canvas.pixels(), within) else {
                            continue;
                        };
                        // of a row at the edge of the list only its upper corners are in sight: how round they are, not
                        // where it is
                        if r.h <= MARGIN {
                            continue;
                        }
                        got.entry((format!("{place}.{what}"), i as u32))
                            .and_modify(|v| v[0] = union(v[0], r))
                            .or_insert_with(|| vec![r]);
                    }
                }
            }
        }
        let kept = sh.app.studio.header.clone();
        sh.app.studio.header.meter_left = (0.9, 0.95);
        sh.app.studio.header.meter_right = (0.9, 0.95);
        sh.render();
        sh.app.studio.header = kept;
        let top = Rect::new(0.0, 0.0, studio::viewport().0, 52.0);
        if let Some(r) = changed(&sh, &base, sh.canvas.pixels(), top) {
            got.insert(("header.meter".into(), 0), vec![r]);
        }
        all.lock().unwrap().insert(format!("{name} {w}x{h}"), got);
    });
    let all = all.into_inner().unwrap();
    if !all.is_empty() {
        report("painted parts", &compare("painted", &all, MARGIN));
    }
}

/// What stands out from the surface inside a control: the pixels that are not the colour of the surface in the same row, at
/// the left edge. "Not the colour" is measured against the strongest difference in the control, so that the colours and
/// the contrast may change. `None`: nothing stands out.
fn ink(px: &[u32], stride: usize, r: Rect) -> Option<Rect> {
    let edge = (r.w.min(r.h) * 0.19) as usize;
    let (l, right) = (r.x as usize + edge, r.right() as usize - edge);
    let rows = r.y as usize + edge..r.bottom() as usize - edge;
    let light = |p: u32| (p >> 16 & 255) as i32 * 3 + (p >> 8 & 255) as i32 * 6 + (p & 255) as i32;
    let far = |x: usize, y: usize| {
        let row = y * stride;
        light(px[row + x]) - light(px[row + l])
    };
    // the ink is the lighter or the darker one of the two, whichever is stronger; the other one is its shadow
    let all = rows.clone().flat_map(|y| (l..right).map(move |x| (x, y)));
    let (mut dark, mut bright) = (0, 0);
    for (x, y) in all.clone() {
        dark = dark.min(far(x, y));
        bright = bright.max(far(x, y));
    }
    let top = if bright >= -dark { bright } else { dark };
    if top.abs() < 300 {
        return None;
    }
    let mut b: Option<[usize; 4]> = None;
    for (x, y) in all.filter(|&(x, y)| far(x, y) * top.signum() * 100 > top.abs() * 18) {
        let b = b.get_or_insert([x, y, x, y]);
        *b = [b[0].min(x), b[1].min(y), b[2].max(x), b[3].max(y)];
    }
    b.map(|[x0, y0, x1, y1]| {
        Rect::new(
            x0 as f32,
            y0 as f32,
            (x1 - x0 + 1) as f32,
            (y1 - y0 + 1) as f32,
        )
    })
}

/// The middle of what stands out from the surface inside a control, each pixel weighted by how much it stands out. A picture
/// that moves by one pixel moves this by exactly one; another colour or contrast hardly changes it, as every weight changes
/// by the same share. No picture, or a picture that `ink` does not see either: `None`.
fn ink_centre(px: &[u32], stride: usize, r: Rect) -> Option<Rect> {
    ink(px, stride, r)?;
    let edge = (r.w.min(r.h) * 0.19) as usize;
    let (l, right) = (r.x as usize + edge, r.right() as usize - edge);
    let rows = r.y as usize + edge..r.bottom() as usize - edge;
    let light = |p: u32| (p >> 16 & 255) as i32 * 3 + (p >> 8 & 255) as i32 * 6 + (p & 255) as i32;
    let far = |x: usize, y: usize| light(px[y * stride + x]) - light(px[y * stride + l]);
    let all = rows.flat_map(|y| (l..right).map(move |x| (x, y)));
    let top = all
        .clone()
        .map(|(x, y)| far(x, y))
        .max_by_key(|v| v.abs())? as f64;
    let (mut n, mut sx, mut sy) = (0.0, 0.0, 0.0);
    for (x, y) in all {
        // the shades of the surface itself have no weight
        let w = (far(x, y) as f64 / top - 0.02).max(0.0);
        n += w;
        sx += w * (x as f64 + 0.5);
        sy += w * (y as f64 + 0.5);
    }
    Some(Rect::new((sx / n) as f32, (sy / n) as f32, 0.0, 0.0))
}

/// The picture or the letter on a button stays where it is and as large as it is, on every screen. The ink of an icon has
/// soft edges, and another look may give it a shade more or less there: an edge may be `EDGE` points away. Its middle hardly
/// feels that, so it may be only `CENTRE` away: a picture that was moved by two points is found also when its edges just pass.
///
/// These records are of the application before its new look, whose shaded pictures have their weight elsewhere. One pixel is
/// found by the third comparison, with the weighted middle of the approved look (`icon_centres`): it passes within 0.45, so
/// a picture that then moves by one pixel is at least 0.55 away, whatever the theme. `every_icon_is_painted_in_its_exact_square`
/// does the same without pixels.
#[test]
fn icons_keep_their_place_and_size_in_every_control() {
    const EDGE: f32 = 2.0;
    const CENTRE: f32 = 1.5;
    // less than half a pixel: a move of one pixel is found whatever the theme adds or takes
    const WEIGHTED: f32 = 0.45;
    // drawn by value, not a picture on a surface
    let values = [
        "mixer.meter",
        "mixer.pan",
        "mixer.fader",
        "insert.meter",
        "insert.pan",
        "insert.fader",
        "rack.volume",
        "rack.pan",
        "rack.step",
        "track.resize",
        "track.name",
        "ruler",
    ];
    let mut jobs: Vec<(&Scene, u32, u32)> = SCENES.iter().map(|s| (s, 1480, 900)).collect();
    jobs.push((scene("studio-mixer"), 1480, 720));
    jobs.push((scene("studio-mixer"), 1920, 1080));
    let all = Mutex::new(Record::new());
    let centres = Mutex::new(Record::new());
    in_parallel(&jobs, |&(s, w, h)| {
        let Some(mut sh) = s.shell(w, h, 1.0) else {
            return no_font();
        };
        sh.render();
        if sh.layout().scale != 1.0 {
            return;
        }
        let bar = sh.to_device(0.0, 0.0).1 as f32;
        let (vw, vh) = studio::viewport();
        let boxes = scan(&mut sh.app, vw, vh);
        let window = Rect::new(0.0, 0.0, vw, vh);
        // under the open Render window (and in its shadow) the window would be measured, not the button
        let over = sh
            .app
            .studio
            .render
            .window_open
            .then(|| yamaar_ui::render_page::layout::window_rect(vw, vh).inflate(8.0));
        let (mut icons, mut middles) = (Boxes::new(), Boxes::new());
        for ((id, index), rects) in &boxes {
            if values.contains(&id.as_str()) {
                continue;
            }
            for r in rects {
                // a small control, or the icon in front of a row
                let row = ["browser.section", "browser.category", "dash.nav"];
                let r = match row.contains(&id.as_str()) {
                    true => Rect::new(r.x, r.y, r.h.min(34.0) + 2.0, r.h),
                    false => *r,
                };
                let fits = r.w.max(r.h) <= 38.0 && r.w.min(r.h) >= 14.0;
                let c = r.center();
                let on_top = control_at(&mut sh.app, c.x, c.y)
                    .is_some_and(|(i, n, _)| i == *id && n == *index);
                sh.app.tip_leave();
                let covered = over.is_some_and(|o| o.intersects(&r));
                if fits && on_top && !covered && inside(r, window, 0.0) {
                    let r = r.translate(0.0, bar);
                    if let Some(i) = ink(sh.canvas.pixels(), w as usize, r) {
                        icons.entry((id.clone(), *index)).or_default().push(i);
                        let m = ink_centre(sh.canvas.pixels(), w as usize, r);
                        middles.entry((id.clone(), *index)).or_default().extend(m);
                    }
                }
            }
        }
        let key = format!("{} {w}x{h}", s.name);
        centres.lock().unwrap().insert(key.clone(), middles);
        all.lock().unwrap().insert(key, icons);
    });
    let all = all.into_inner().unwrap();
    if !all.is_empty() {
        let n: usize = all
            .values()
            .map(|b| b.values().map(Vec::len).sum::<usize>())
            .sum();
        println!("{n} icons compared");
        report("icons", &compare("icons", &all, EDGE));
        report(
            "the middle of icons",
            &compare_centres("icons", &all, CENTRE),
        );
        let centres = centres.into_inner().unwrap();
        report(
            "the weighted middle of icons",
            &compare("icon_centres", &centres, WEIGHTED),
        );
    }
}

/// Every icon of every screen, in a button of any size, in a row or alone, is painted in exactly the square it had before the
/// new look: place and size to a fiftieth of a pixel, in all scenes, in other window sizes and at another scale. The square is
/// asked from the painter, so this holds for every theme alike.
#[test]
fn every_icon_is_painted_in_its_exact_square() {
    let mut jobs: Vec<(&Scene, u32, u32, f32)> =
        SCENES.iter().map(|s| (s, 1480, 900, 1.0)).collect();
    for name in [
        "studio-mixer",
        "studio-midi-editor",
        "project-beat-station",
        "dashboard-home",
    ] {
        for (w, h, scale) in [
            (1000, 640, 1.0),
            (1280, 720, 1.0),
            (1920, 1080, 1.0),
            (2960, 1800, 2.0),
        ] {
            jobs.push((scene(name), w, h, scale));
        }
    }
    let all = Mutex::new(Record::new());
    in_parallel(&jobs, |&(s, w, h, scale)| {
        let Some(mut sh) = s.shell(w, h, scale) else {
            return no_font();
        };
        let mut icons = Boxes::new();
        for (name, square) in yamaar_ui::glyphs::trace::during(|| sh.render()) {
            icons.entry((name, 0)).or_default().push(square);
        }
        for v in icons.values_mut() {
            // the order in which they are painted does not matter
            v.sort_by(|a, b| (a.y, a.x).partial_cmp(&(b.y, b.x)).unwrap());
        }
        let key = format!("{} {w}x{h}", s.name);
        all.lock().unwrap().insert(key, icons);
    });
    let all = all.into_inner().unwrap();
    if !all.is_empty() {
        let n: usize = all.values().flat_map(|b| b.values().map(Vec::len)).sum();
        println!("{n} painted icons compared");
        report("painted icons", &compare("icon_squares", &all, 0.02));
    }
}

/// Every icon of the family fills the same part of its square. Drawn alone and large on black, where its shadow does not
/// show, so this is the shape itself, to a hundredth of the square.
#[test]
fn every_icon_keeps_its_shape_size() {
    use yamaar_ui::glyphs::{draw, Glyph, Look};
    const SIDE: u32 = 240;
    let p = yamaar_ui::palette::preset_palette(0);
    let mut all = Boxes::new();
    for g in Glyph::ALL {
        let mut c = yamaar_gfx::Canvas::new(SIDE + 80, SIDE + 80, 1.0);
        c.begin_frame(None);
        c.clear(yamaar_gfx::Color::BLACK);
        let area = Rect::new(40.0, 40.0, SIDE as f32, SIDE as f32);
        draw(&mut c, &p, g, area, Look::default());
        let ink = c.pixels().iter().enumerate();
        let ink = ink.filter(|(_, v)| *v & 0xf0f0f0 != 0).map(|(i, _)| {
            let i = i as u32;
            (i % (SIDE + 80), i / (SIDE + 80))
        });
        let b = ink.fold([u32::MAX, u32::MAX, 0, 0], |b, (x, y)| {
            [b[0].min(x), b[1].min(y), b[2].max(x), b[3].max(y)]
        });
        let r = Rect::new(
            b[0] as f32 - 40.0,
            b[1] as f32 - 40.0,
            (b[2] + 1 - b[0]) as f32,
            (b[3] + 1 - b[1]) as f32,
        );
        all.insert((format!("{g:?}"), 0), vec![r]);
    }
    let all = Record::from([(format!("glyphs {SIDE}x{SIDE}"), all)]);
    report("icon shapes", &compare("glyphs", &all, 3.0));
}

/// Keys: every command has the keys it had.
#[test]
fn keyboard_shortcuts_stay() {
    use yamaar_ui::settings::shortcuts::ALL_COMMANDS;
    let app = StudioApp::new();
    let keys: Vec<String> = ALL_COMMANDS
        .iter()
        .map(|c| {
            let k = app.studio.settings.shortcuts.keys(*c);
            let k: Vec<String> = k
                .iter()
                .map(|k| {
                    let mut s = String::new();
                    for (on, name) in [(k.ctrl, "Ctrl "), (k.shift, "Shift "), (k.alt, "Alt ")] {
                        if on {
                            s += name;
                        }
                    }
                    format!("{s}{:?}", k.code)
                })
                .collect();
            format!("{}: {}", c.label(), k.join(", "))
        })
        .collect();
    assert_eq!(
        keys,
        [
            "Play / pause: Space",
            "Return to start: Home",
            "Undo: Ctrl Char('z')",
            "Redo: Ctrl Char('y'), Ctrl Shift Char('z')",
            "Save project: Ctrl Char('s')",
            "Interface scale larger: Ctrl Char('+'), Ctrl Char('='), Ctrl Shift Char('+'), Ctrl Shift Char('='), Ctrl NumAdd",
            "Interface scale smaller: Ctrl Char('-'), Ctrl Shift Char('_'), Ctrl Shift Char('-'), Ctrl NumSub",
            "Interface scale automatic: Ctrl Char('0'), Ctrl Num0",
        ]
    );
}

/// The menus: the same entries in the same order with the same keys, at the same places.
#[test]
fn menus_keep_their_entries_order_and_places() {
    use yamaar_ui::appmenu::Entry;
    if cfg!(target_os = "macos") {
        eprintln!("SKIP menus: macOS names the keys differently");
        return;
    }
    let Some(mut sh) = scene("studio-menu-bar").shell(1480, 900, 1.0) else {
        return no_font();
    };
    let fonts = yamaar_ui::lcd::UiFonts::load().unwrap();
    let mut out = String::new();
    let titles = yamaar_ui::lookandfeel::menu_title_rects(&fonts);
    fn list(out: &mut String, depth: usize, entries: &[Entry]) {
        for e in entries {
            let pad = "  ".repeat(depth);
            let _ = match e {
                Entry::Separator => writeln!(out, "{pad}----"),
                Entry::Item(i) => writeln!(out, "{pad}{} [{}]", i.text, i.shortcut),
                Entry::Sub(name, v) => {
                    let r = writeln!(out, "{pad}{name} >");
                    list(out, depth + 1, v);
                    r
                }
            };
        }
    }
    let places = |out: &mut String, app: &StudioApp| {
        for (text, on, r) in app.menu_entries() {
            let off = if on { "" } else { " (off)" };
            let _ = writeln!(out, "  {text}{off} @{}", show(&r));
        }
    };
    for (i, r) in titles.iter().enumerate() {
        let name = yamaar_ui::lookandfeel::MENU_NAMES[i];
        let _ = writeln!(out, "menu {name} @{}", show(r));
        list(&mut out, 1, &sh.app.bar_menu(i));
        sh.app.open_menu(i, r.x);
        let _ = writeln!(out, "{name}, open");
        places(&mut out, &sh.app);
        sh.app.menu_bar_down(1400.0, &fonts);
    }
    // the menus of buttons (left button) and of places (right button)
    let boxes = layout_of(&mut sh);
    let at = |id: &str, i: u32| boxes[&(id.to_string(), i)][0].center();
    let clip = at("region.clip", 0);
    let audio = (sh.app.studio.tracks.iter())
        .position(|t| t.kind == yamaar_ui::arrangement::RowKind::Audio)
        .unwrap();
    for (name, c, right) in [
        ("Snap", at("clipbar.snap", 0), false),
        ("Insert", at("clipbar.insert", 0), false),
        ("Track", at("track.menu", 1), false),
        ("Input", at("mixer.input", audio as u32), false),
        ("Output", at("mixer.output", 1), false),
        ("Clip, right button", clip, true),
        ("Track name, right button", at("track.name", 1), true),
        ("Write, right button", at("header.write", 0), true),
    ] {
        if right {
            sh.app.context_click(c.x, c.y);
        } else {
            sh.app.mouse_down(c.x, c.y);
            sh.app.mouse_up_at(Some((c.x, c.y)));
        }
        let _ = writeln!(out, "{name}");
        places(&mut out, &sh.app);
        sh.app.key(yamaar_ui::app::AppKey::Escape);
        assert!(sh.app.menu_entries().is_empty(), "{name}: still open");
    }
    let want = recorded_text("menus", &out);
    // the boxes follow the width of the text
    let same_font = recorded_font(&fonts);
    let cut = |l: &str| match l.rsplit_once(" @") {
        Some((l, _)) if !same_font => l.to_string(),
        _ => l.to_string(),
    };
    let problems: Vec<String> = (0..want.lines().count().max(out.lines().count()))
        .filter_map(|i| {
            let line = |t: &str| t.lines().nth(i).map(cut).unwrap_or_default();
            let (a, b) = (line(&want), line(&out));
            (a != b).then(|| format!("line {}: {a:?} -> {b:?}", i + 1))
        })
        .collect();
    report("menus", &problems);
}
