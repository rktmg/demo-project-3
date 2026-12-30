//! `yamaar-gui` - the GUI foundation demo.
//!
//! ```text
//! yamaar-gui                         open the demo window
//! yamaar-gui --screenshot out.png    render one frame headlessly (no window) and write a PNG
//!            [--size 1280x800] [--scale 2] [--theme teal|violet]
//!            [--scenario default|playing|menu|context|tooltip|typing|scrolled|narrow]
//! yamaar-gui                         open the Studio window (the faithful UI; --foundation-demo: the old widget demo)
//! yamaar-gui project.json [--no-audio]   open a project (tracks/clips/tempo from the file, audio through the engine)
//! yamaar-gui --write-sample-project out.json
//! yamaar-gui --studio-screenshot out.png [--page N] [--dashboard] [--project file]
//! yamaar-gui --studio-selftest [out.png]   real window + synthetic clicks on the Studio UI
//! yamaar-gui --selftest [out.png]    open a real window, drive it with synthetic input, verify the results, exit 0/1
//! ```
//! Environment: `YAMAAR_SCALE=2` forces the display scale factor (HiDPI test on a 1x screen).
// Windows: a program with windows only; without this the system opens a console window next to it
#![cfg_attr(windows, windows_subsystem = "windows")]

use yamaar_app::gui::Shell;
use yamaar_gfx::{Point, Rect};
use yamaar_ui::{Event, Key, Modifiers, MouseButton, Theme};
use yamaar_window::WindowConfig;

fn parse_size(s: &str) -> Option<(u32, u32)> {
    let (a, b) = s.split_once('x')?;
    Some((a.parse().ok()?, b.parse().ok()?))
}

fn center(r: Rect) -> Point {
    r.center()
}

fn click(sh: &mut Shell, p: Point, t: f64) {
    sh.tick_to(t);
    sh.feed(&Event::MouseMove { pos: p });
    sh.feed(&Event::MouseDown {
        pos: p,
        button: MouseButton::Left,
    });
    sh.feed(&Event::MouseUp {
        pos: p,
        button: MouseButton::Left,
    });
}

fn scenario(sh: &mut Shell, name: &str) {
    let ids_play = sh.demo.ids.play;
    match name {
        "default" => {}
        "playing" => {
            let p = center(sh.ui.rect(ids_play));
            click(sh, p, 100.0);
            for i in 1..=40 {
                sh.tick_to(100.0 + i as f64 * 30.0);
            }
        }
        "menu" => {
            let p = center(sh.ui.rect(sh.demo.ids.snap));
            click(sh, p, 100.0);
            let r = sh.ui.rect(sh.demo.ids.snap);
            sh.feed(&Event::MouseMove {
                pos: Point::new(r.x + 20.0, r.bottom() + 2.0 + 4.0 + 24.0 * 2.5),
            });
        }
        "context" => {
            let r = sh.ui.rect(sh.demo.ids.playlist);
            let p = Point::new(r.x + 300.0, r.y + 120.0);
            sh.tick_to(100.0);
            sh.feed(&Event::MouseMove { pos: p });
            sh.feed(&Event::MouseDown {
                pos: p,
                button: MouseButton::Right,
            });
            sh.feed(&Event::MouseUp {
                pos: p,
                button: MouseButton::Right,
            });
            sh.feed(&Event::MouseMove {
                pos: Point::new(p.x + 30.0, p.y + 4.0 + 24.0 * 1.5),
            });
        }
        "tooltip" => {
            let p = center(sh.ui.rect(sh.demo.ids.record));
            sh.tick_to(100.0);
            sh.feed(&Event::MouseMove { pos: p });
            sh.tick_to(900.0);
        }
        "typing" => {
            let p = center(sh.ui.rect(sh.demo.ids.bpm));
            click(sh, p, 100.0);
            let cmd = Modifiers {
                ctrl: true,
                ..Modifiers::NONE
            };
            sh.feed(&Event::KeyDown {
                key: Key::Char('a'),
                mods: cmd,
            });
            for c in "140.5".chars() {
                sh.feed(&Event::Text(c));
            }
        }
        "scrolled" => {
            let r = sh.ui.rect(sh.demo.ids.browser_scroll);
            sh.feed(&Event::Wheel {
                pos: center(r),
                dx: 0.0,
                dy: 3.0,
            });
            let m = sh.ui.rect(sh.demo.ids.mixer_scroll);
            sh.feed(&Event::Wheel {
                pos: center(m),
                dx: 3.0,
                dy: 0.0,
            });
        }
        "narrow" => {}
        _ => eprintln!("unknown scenario '{name}', using default"),
    }
}

fn screenshot(args: &[String]) -> i32 {
    let get = |k: &str| {
        args.iter()
            .position(|a| a == k)
            .and_then(|i| args.get(i + 1))
            .cloned()
    };
    let Some(out) = get("--screenshot") else {
        return 2;
    };
    let (w, h) = get("--size")
        .and_then(|s| parse_size(&s))
        .unwrap_or((1280, 800));
    let scale: f32 = get("--scale").and_then(|s| s.parse().ok()).unwrap_or(1.0);
    let theme = if get("--theme").as_deref() == Some("violet") {
        Theme::violet()
    } else {
        Theme::studio()
    };
    let name = get("--scenario").unwrap_or_else(|| "default".into());
    let (w, h) = if name == "narrow" {
        (yamaar_app::gui::MIN_WINDOW.0, yamaar_app::gui::MIN_WINDOW.1)
    } else {
        (w, h)
    };
    let mut sh = Shell::headless(w, h, scale, theme);
    if get("--theme").as_deref() == Some("violet") {
        sh.feed(&Event::MouseMove {
            pos: Point::new(-5.0, -5.0),
        });
        let r = sh.ui.rect(sh.demo.ids.mode_tabs);
        click(&mut sh, Point::new(r.right() - 20.0, r.center().y), 10.0);
        sh.feed(&Event::MouseMove {
            pos: Point::new(-5.0, -5.0),
        });
    }
    scenario(&mut sh, &name);
    sh.ui.invalidate_all();
    sh.render();
    match sh.save_png(&out) {
        Ok(()) => {
            let (pw, ph) = sh.canvas.device_size();
            println!("wrote {out} ({pw}x{ph} px, scale {scale}, scenario {name})");
            0
        }
        Err(e) => {
            eprintln!("cannot write {out}: {e}");
            1
        }
    }
}

/// `--studio-screenshot out.png [--page N] [--dashboard]`: renders the Studio UI headlessly at 1480 x 900.
fn studio_screenshot(args: &[String], i: usize) -> i32 {
    let Some(out) = args.get(i + 1) else {
        eprintln!("usage: --studio-screenshot out.png [--page N] [--dashboard]");
        return 2;
    };
    let Some(mut sh) = yamaar_app::gui::studio_shell::StudioShell::headless(1480, 900) else {
        eprintln!("no system font found");
        return 1;
    };
    if let Some(path) = args
        .iter()
        .position(|a| a == "--project")
        .and_then(|k| args.get(k + 1))
    {
        if let Err(e) = sh.load_project(path, false) {
            eprintln!("{e}");
            return 1;
        }
    }
    if let Some(p) = args
        .iter()
        .position(|a| a == "--page")
        .and_then(|k| args.get(k + 1))
        .and_then(|v| v.parse().ok())
    {
        sh.app.studio.open_page = p;
    }
    if args.iter().any(|a| a == "--dashboard") {
        sh.app.screen = yamaar_ui::app::Screen::Dashboard;
    }
    if args.iter().any(|a| a == "--open-snap") {
        sh.app.mouse_down(892.0, 97.0);
    }
    if args.iter().any(|a| a == "--lasso-demo") {
        sh.app.studio.selected_tool = 1;
        sh.app.mouse_down(700.0, 200.0);
        for p in [(900.0, 190.0), (960.0, 260.0), (760.0, 300.0)] {
            sh.app.mouse_drag(p.0, p.1);
        }
    }
    if args
        .iter()
        .any(|a| a == "--context-demo" || a == "--rename-demo")
    {
        // right-click on the first clip (the MIDI one in the demo); --rename-demo continues into the prompt
        let g = yamaar_ui::studio::nav_geometry();
        let rows = yamaar_ui::studio::arrangement_rows(&sh.app.studio);
        let r = yamaar_ui::arrangement::clip_rect(
            &sh.app.studio.view,
            &rows[sh.app.studio.clips[0].row],
            &sh.app.studio.clips[0],
        );
        sh.app
            .context_click(g.hbar.x + r.x + 40.0, 144.0 + r.y + r.h * 0.5);
        if args.iter().any(|a| a == "--rename-demo") {
            if let Some(e) = sh
                .app
                .menu_entries()
                .into_iter()
                .find(|e| e.0 == "Rename...")
            {
                sh.app.mouse_down(e.2.x + 10.0, e.2.y + 10.0);
            }
        }
    }
    if args.iter().any(|a| a == "--track-menu-demo") {
        // right-click on the Bass header, then hover its Colour entry to open the sub menu
        sh.app.context_click(420.0, 144.0 + 3.0 * 72.0 + 20.0);
        if let Some(e) = sh.app.menu_entries().into_iter().find(|e| e.0 == "Colour") {
            sh.app.mouse_move(e.2.x + 20.0, e.2.y + 10.0);
        }
    }
    if args
        .iter()
        .any(|a| a == "--lanes-demo" || a == "--icon-demo")
    {
        // Bass: minimized; Drums folder: collapsed; Lead Synth: automation lane with three points
        let find = |a: &yamaar_ui::app::StudioApp, n: &str| {
            a.studio
                .tracks
                .iter()
                .position(|t| t.header.name == n)
                .unwrap()
        };
        let pick = |a: &mut yamaar_ui::app::StudioApp, row: usize, text: &str| {
            let rows = yamaar_ui::studio::arrangement_rows(&a.studio);
            a.context_click(
                420.0,
                144.0 + rows[row].y - a.studio.nav.scroll_y.floor() + 14.0,
            );
            if let Some(e) = a.menu_entries().into_iter().find(|e| e.0 == text) {
                a.mouse_down(e.2.x + 10.0, e.2.y + 10.0);
            }
        };
        let (bass, drums, lead) = (
            find(&sh.app, "Bass"),
            find(&sh.app, "Drums"),
            find(&sh.app, "Lead Synth"),
        );
        pick(&mut sh.app, lead, "Show automation lane");
        pick(&mut sh.app, bass, "Minimize track");
        pick(&mut sh.app, drums, "Collapse folder");
        let lead = find(&sh.app, "Lead Synth");
        let g = yamaar_ui::studio::nav_geometry();
        let rows = yamaar_ui::studio::arrangement_rows(&sh.app.studio);
        let ly = 144.0 + rows[lead].y - sh.app.studio.nav.scroll_y.floor() + rows[lead].base_h;
        for (bx, vy) in [(60.0, 40.0), (200.0, 12.0), (340.0, 30.0)] {
            sh.app.double_click(g.hbar.x + bx, ly + vy);
        }
        if args.iter().any(|a| a == "--icon-demo") {
            pick(&mut sh.app, lead, "Choose Track Icon...");
        }
    }
    if args.iter().any(|a| a == "--browser-demo") {
        // open Desktop (real folder listing), open the first folder in place and select a sample
        let lay = yamaar_ui::browser::BrowserLayout::new(
            yamaar_gfx::Rect::new(0.0, 52.0, 320.0, 824.0),
            None,
        );
        sh.app
            .mouse_down(lay.chips[6].x + 40.0, lay.chips[6].y + 10.0);
        let lay = yamaar_ui::browser::BrowserLayout::new(
            yamaar_gfx::Rect::new(0.0, 52.0, 320.0, 824.0),
            Some(6),
        );
        let l = lay.list.unwrap();
        sh.app.mouse_down(l.x + 40.0, l.y + 10.0);
        sh.app.mouse_up();
        sh.app.mouse_down(l.x + 40.0, l.y + 38.0 * 2.0 + 10.0);
        sh.app.mouse_up();
    }
    if args.iter().any(|a| a == "--template-demo") {
        // open Templates, double-click "Music Production": the host builds and shows the project
        let area = yamaar_gfx::Rect::new(0.0, 52.0, 320.0, 824.0);
        let lay = yamaar_ui::browser::BrowserLayout::new(area, None);
        sh.app
            .mouse_down(lay.chips[8].x + 40.0, lay.chips[8].y + 10.0);
        let l = yamaar_ui::browser::BrowserLayout::new(area, Some(8))
            .list
            .unwrap();
        sh.app.tick(1.0);
        for _ in 0..2 {
            sh.app.mouse_down(l.x + 60.0, l.y + 38.0 * 2.0 + 10.0);
            sh.app.mouse_up();
            sh.app.tick(0.1);
        }
        sh.pump_project_requests();
    }
    if args.iter().any(|a| a == "--rack-demo") {
        // Templates > Beat Making, then the Beat Station tab with a selected step and a 140 bpm playhead
        let area = yamaar_gfx::Rect::new(0.0, 52.0, 320.0, 824.0);
        let lay = yamaar_ui::browser::BrowserLayout::new(area, None);
        sh.app
            .mouse_down(lay.chips[8].x + 40.0, lay.chips[8].y + 10.0);
        let l = yamaar_ui::browser::BrowserLayout::new(area, Some(8))
            .list
            .unwrap();
        sh.app.tick(1.0);
        for _ in 0..2 {
            sh.app.mouse_down(l.x + 60.0, l.y + 38.0 * 1.0 + 10.0);
            sh.app.mouse_up();
            sh.app.tick(0.1);
        }
        sh.pump_project_requests();
        sh.app.studio.open_page = 5;
        sh.app.studio.rack.selected_channel = 2;
        sh.app.studio.rack.selected_step = Some(4);
    }
    if args.iter().any(|a| a == "--insert-demo") {
        // Effects open; add Compressor + Reverb to the first audio track and EQ to the Master through the Browser actions
        let area = yamaar_gfx::Rect::new(0.0, 52.0, 320.0, 824.0);
        let lay = yamaar_ui::browser::BrowserLayout::new(area, None);
        sh.app
            .mouse_down(lay.chips[3].x + 40.0, lay.chips[3].y + 10.0);
        let l = yamaar_ui::browser::BrowserLayout::new(area, Some(3))
            .list
            .unwrap();
        for (track, row) in [(1usize, 1.0f32), (1, 2.0), (4, 0.0)] {
            for (i, t) in sh.app.studio.tracks.iter_mut().enumerate() {
                t.header.selected = i == track;
            }
            sh.app.tick(1.0);
            for _ in 0..2 {
                sh.app.mouse_down(l.x + 60.0, l.y + 38.0 * row + 10.0);
                sh.app.mouse_up();
                sh.app.tick(0.1);
            }
        }
    }
    if args.iter().any(|a| a == "--insert-demo") {
        sh.app.studio.tracks[1].lane.insert_off = vec![false, true];
        // right-click the second slot of the Kick strip: its menu
        sh.app
            .context_click(325.0 + 86.0 + 40.0, 586.0 + 24.0 + 17.0 + 7.0);
    }
    if args.iter().any(|a| a == "--plugins-demo") {
        let st = &mut sh.app.studio;
        let k = st
            .tracks
            .iter()
            .position(|t| t.header.name == "Kick")
            .unwrap();
        for (i, t) in st.tracks.iter_mut().enumerate() {
            t.header.selected = i == k;
        }
        st.tracks[k].lane.inserts = vec!["eq".into(), "compressor".into(), "reverb".into()];
        st.tracks[k].lane.insert_off = vec![false, false, false];
        let mut eq = yamaar_ui::fxmath::default_params("eq").unwrap();
        eq[1] = 0.78;
        eq[4] = 0.35;
        eq[7] = 0.7;
        eq[10] = 0.62;
        st.tracks[k].lane.insert_params = vec![
            eq,
            yamaar_ui::fxmath::default_params("compressor").unwrap(),
            yamaar_ui::fxmath::default_params("reverb").unwrap(),
        ];
        st.plugin_sel = 0;
        st.open_page = 3;
    }
    if args.iter().any(|a| a == "--sc-demo") {
        let st = &mut sh.app.studio;
        let k = st
            .tracks
            .iter()
            .position(|t| t.header.name == "Bass")
            .unwrap_or(0);
        for (i, t) in st.tracks.iter_mut().enumerate() {
            t.header.selected = i == k;
        }
        let kick = st
            .tracks
            .iter()
            .position(|t| t.header.name == "Kick")
            .unwrap_or(0);
        for (i, t) in st.tracks.iter_mut().enumerate() {
            t.id = i as i64 + 1;
        }
        let kid = st.tracks[kick].id;
        st.tracks[k].lane.inserts = vec!["compressor".into()];
        st.tracks[k].lane.insert_off = vec![false];
        st.tracks[k].lane.insert_params =
            vec![yamaar_ui::fxmath::default_params("compressor").unwrap()];
        st.tracks[k].lane.insert_sc = vec![(kid, true)];
        st.plugin_sel = 0;
        st.open_page = 3;
    }
    if args.iter().any(|a| a == "--tune-demo") {
        let st = &mut sh.app.studio;
        let k = st
            .tracks
            .iter()
            .position(|t| t.kind == yamaar_ui::arrangement::RowKind::Audio)
            .unwrap_or(0);
        for (i, t) in st.tracks.iter_mut().enumerate() {
            t.header.selected = i == k;
        }
        use yamaar_fxparams::tune as t;
        let mut p = t::default_params();
        p[t::KEY] = t::param_normalised(t::KEY, 9.0);
        p[t::SCALE] = t::param_normalised(t::SCALE, 1.0);
        t::apply_mode(&mut p, 1);
        st.tracks[k].lane.inserts = vec!["eq".into(), "tune".into()];
        st.tracks[k].lane.insert_off = vec![false, false];
        st.tracks[k].lane.insert_params = vec![yamaar_ui::fxmath::default_params("eq").unwrap(), p];
        st.plugin_sel = 1;
        st.open_page = 3;
    }
    if args.iter().any(|a| a == "--device-demo") {
        let st = &mut sh.app.studio;
        let k = st
            .tracks
            .iter()
            .position(|t| t.header.name == "Kick")
            .unwrap();
        for (i, t) in st.tracks.iter_mut().enumerate() {
            t.header.selected = i == k;
        }
        st.tracks[k].lane.inserts = vec!["eq".into(), "compressor".into(), "reverb".into()];
        st.tracks[k].lane.insert_off = vec![false, true, false];
        st.device_expanded = vec![false, true];
        st.open_page = 1;
    }
    if args.iter().any(|a| a == "--midi-demo") {
        // write a two-track MIDI file, list it under Desktop and import it with a double click
        fn chunk(tag: &[u8], body: &[u8]) -> Vec<u8> {
            let mut v = tag.to_vec();
            v.extend((body.len() as u32).to_be_bytes());
            v.extend(body);
            v
        }
        let mut smf = chunk(b"MThd", &[0, 1, 0, 2, 0x01, 0xE0]);
        let mut a = vec![0, 0xFF, 3, 5, b'C', b'h', b'o', b'r', b'd'];
        for (i, p) in [60u8, 64, 67, 72, 67, 64].iter().enumerate() {
            a.extend([
                if i == 0 { 0 } else { 0 },
                0x90,
                *p,
                70 + 8 * i as u8,
                0x83,
                0x60,
                0x80,
                *p,
                0,
            ]);
        }
        a.extend([0, 0xFF, 0x2F, 0]);
        smf.extend(chunk(b"MTrk", &a));
        let mut b = vec![0, 0xFF, 3, 4, b'B', b'a', b's', b's'];
        for p in [36u8, 36, 43, 36] {
            b.extend([0, 0x90, p, 110, 0x87, 0x40, 0x80, p, 0]);
        }
        b.extend([0, 0xFF, 0x2F, 0]);
        smf.extend(chunk(b"MTrk", &b));
        let dir = std::env::temp_dir().join("yamaar-midi-demo");
        let _ = std::fs::create_dir_all(dir.join("Desktop"));
        let _ = std::fs::write(dir.join("Desktop").join("demo groove.mid"), &smf);
        sh.app.set_browser_source(Box::new(
            yamaar_app::browser_source::FsSource::without_prefs(dir.clone()),
        ));
        let lay = yamaar_ui::browser::BrowserLayout::new(
            yamaar_gfx::Rect::new(0.0, 52.0, 320.0, 824.0),
            None,
        );
        sh.app
            .mouse_down(lay.chips[6].x + 40.0, lay.chips[6].y + 10.0);
        let lay = yamaar_ui::browser::BrowserLayout::new(
            yamaar_gfx::Rect::new(0.0, 52.0, 320.0, 824.0),
            Some(6),
        );
        let l = lay.list.unwrap();
        sh.app.tick(1.0);
        for _ in 0..2 {
            sh.app.mouse_down(l.x + 60.0, l.y + 10.0);
            sh.app.mouse_up();
            sh.app.tick(0.1);
        }
    }
    if args
        .iter()
        .any(|a| a == "--samples-demo" || a == "--settings-demo")
    {
        let area = yamaar_gfx::Rect::new(0.0, 52.0, 320.0, 824.0);
        let settings = args.iter().any(|a| a == "--settings-demo");
        let sec = if settings {
            yamaar_ui::browser::SETTINGS
        } else {
            4
        };
        let lay = yamaar_ui::browser::BrowserLayout::new(area, None);
        sh.app
            .mouse_down(lay.chips[sec].x + 40.0, lay.chips[sec].y + 10.0);
        let lay = yamaar_ui::browser::BrowserLayout::new(area, Some(sec));
        if !settings {
            let l = lay.list.unwrap();
            sh.app.mouse_down(l.x + 40.0, l.y + 38.0 + 10.0);
            sh.app.mouse_up();
            sh.app.preview_requests.clear();
            sh.app
                .set_preview_state(yamaar_ui::browser::PlayerState::Playing, 0.4);
            if args.iter().any(|a| a == "--stars") {
                for row in [0.0f32, 2.0] {
                    sh.app.mouse_down(l.right() - 18.0, l.y + 38.0 * row + 19.0);
                    sh.app.mouse_up();
                }
                // right-click the second row: its menu
                sh.app.context_click(l.x + 60.0, l.y + 38.0 + 10.0);
            }
        } else {
            sh.app.studio.browser.path_text = "~/Music/Loops".into();
            sh.app.studio.browser.path_focus = true;
        }
    }
    if args.iter().any(|a| a == "--clipfield-demo") {
        // select the first clip and open the Length editor with a half-typed value
        let g = yamaar_ui::studio::nav_geometry();
        let rows = yamaar_ui::studio::arrangement_rows(&sh.app.studio);
        let r = yamaar_ui::arrangement::clip_rect(
            &sh.app.studio.view,
            &rows[sh.app.studio.clips[0].row],
            &sh.app.studio.clips[0],
        );
        sh.app
            .mouse_down(g.hbar.x + r.x + 40.0, 144.0 + r.y + r.h * 0.5);
        let f = yamaar_ui::clipbar::field_rects(yamaar_ui::studio::clip_bar_rect())[2];
        sh.app.mouse_down(f.x + f.w * 0.5, f.y + f.h * 0.5);
        for ch in "0.2".chars() {
            sh.app.text_input(ch);
        }
    }
    sh.render();
    match sh.save_png(out) {
        Ok(()) => {
            println!("wrote {out} (1480x900)");
            0
        }
        Err(e) => {
            eprintln!("cannot write {out}: {e}");
            1
        }
    }
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    #[cfg(windows)]
    if !args.is_empty() {
        yamaar_window::win32::attach_parent_console();
    }
    if args.iter().any(|a| a == "--help" || a == "-h") {
        println!(
            "{}",
            include_str!("yamaar_gui.rs")
                .lines()
                .skip(2)
                .take(9)
                .map(|l| l.trim_start_matches("//! ").trim_start_matches("//!"))
                .collect::<Vec<_>>()
                .join("\n")
        );
        return;
    }
    if args.iter().any(|a| a == "--screenshot") {
        std::process::exit(screenshot(&args));
    }
    if let Some(i) = args.iter().position(|a| a == "--write-sample-project") {
        let Some(out) = args.get(i + 1) else {
            eprintln!("usage: --write-sample-project out.json");
            std::process::exit(2);
        };
        let text =
            yamaar_project::write_project_string(&yamaar_app::project_view::sample_project());
        std::process::exit(match std::fs::write(out, text) {
            Ok(()) => 0,
            Err(e) => {
                eprintln!("{out}: {e}");
                1
            }
        });
    }
    if let Some(i) = args.iter().position(|a| a == "--studio-selftest") {
        std::process::exit(yamaar_app::gui::studio_shell::selftest(
            args.get(i + 1).map(|s| s.as_str()),
        ));
    }
    if let Some(i) = args.iter().position(|a| a == "--studio-screenshot") {
        std::process::exit(studio_screenshot(&args, i));
    }
    if let Some(i) = args.iter().position(|a| a == "--selftest") {
        std::process::exit(yamaar_app::gui::selftest::run(
            args.get(i + 1).map(|s| s.as_str()),
        ));
    }
    if !args.iter().any(|a| a == "--foundation-demo") {
        match yamaar_app::gui::studio_shell::StudioShell::with_window(
            &yamaar_app::gui::studio_shell::window_config(),
        ) {
            Ok(mut sh) => {
                let audio = !args.iter().any(|a| a == "--no-audio");
                if let Some(path) = args.iter().find(|a| !a.starts_with("--")) {
                    if let Err(e) = sh.load_project(path, audio) {
                        eprintln!("yamaar-gui: {e}");
                        std::process::exit(1);
                    }
                } else {
                    // no file given: the Dashboard over a new empty project, or the last project (see start_without_file)
                    sh.start_without_file(audio);
                }
                if let Some(n) = &sh.notice {
                    eprintln!("yamaar-gui: {n}");
                }
                sh.run();
                drop(sh); // stops the audio first, then the hosted plug-ins are released and the scan list marks cleared
                yamaar_app::plugins::shutdown();
                return;
            }
            Err(e) => {
                eprintln!("yamaar-gui: {e}");
                std::process::exit(1);
            }
        }
    }
    let cfg = WindowConfig {
        title: "YamAarStudio - GUI Foundation".into(),
        width: 1280,
        height: 800,
        min_width: yamaar_app::gui::MIN_WINDOW.0,
        min_height: yamaar_app::gui::MIN_WINDOW.1,
        ..WindowConfig::default()
    };
    match Shell::with_window(&cfg, Theme::studio()) {
        Ok(mut sh) => sh.run(),
        Err(e) => {
            eprintln!("yamaar-gui: {e}");
            eprintln!("Tip: `yamaar-gui --screenshot out.png` renders without a window.");
            std::process::exit(1);
        }
    }
}
