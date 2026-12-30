//! Button hover feedback for the categories left unfinished by the first pass (`hover_feedback_shell.rs`): sidebar
//! rail, browser chips, Piano Roll toolbar, Audio Editor toolbar + inspector tabs, Device tab, Plugins tab, Beat
//! Station, Settings page, Render page and Notes panel. Each test renders the same "painter" function twice (once
//! with `hover_pos` outside every control, once with it over the control under test) and checks the two renders
//! differ inside that control's own rect, exactly as `hover_feedback_shell.rs`'s `painter_level` module does for the
//! categories it covers. AUTOMATED headless tests.

use yamaar_gfx::{Canvas, Rect};
use yamaar_ui::lcd::UiFonts;
use yamaar_ui::palette::preset_palette;

/// True if the two canvases differ anywhere inside `r` (window-space, inclusive of fractional edges).
fn differs_in(a: &Canvas, b: &Canvas, r: Rect) -> bool {
    for y in (r.y.max(0.0) as u32)..(r.bottom() as u32) {
        for x in (r.x.max(0.0) as u32)..(r.right() as u32) {
            if a.pixmap().get(x, y) != b.pixmap().get(x, y) {
                return true;
            }
        }
    }
    false
}

/// Renders `draw` twice (`None`, then `Some(hover)`) on identically-sized canvases and returns both.
fn render_pair(
    w: u32,
    h: u32,
    hover: (f32, f32),
    mut draw: impl FnMut(&mut Canvas, Option<(f32, f32)>),
) -> (Canvas, Canvas) {
    let mut base = Canvas::new(w, h, 1.0);
    base.begin_frame(None);
    draw(&mut base, None);
    let mut hovered = Canvas::new(w, h, 1.0);
    hovered.begin_frame(None);
    draw(&mut hovered, Some(hover));
    (base, hovered)
}

mod sidebar_rail {
    use super::*;
    use yamaar_ui::sidebar::{draw_rail_ex, RAIL_PAGES};

    // Button i sits at (rect.x + 5, rect.y + 6 + i * 38), 34 x 34 (`draw_rail_ex`).
    fn button_rect(i: usize) -> Rect {
        Rect::new(5.0, 6.0 + i as f32 * 38.0, 34.0, 34.0)
    }

    #[test]
    fn an_unselected_rail_button_hovers() {
        let p = preset_palette(0);
        let rect = Rect::new(0.0, 0.0, 44.0, 400.0);
        let b = button_rect(1);
        let hover = (b.x + 4.0, b.y + 4.0);
        let (base, hovered) = render_pair(44, 400, hover, |c, hp| {
            draw_rail_ex(c, &p, rect, Some(RAIL_PAGES[0]), hp);
        });
        assert!(
            differs_in(&base, &hovered, b),
            "an unselected sidebar rail button must show hover feedback"
        );
    }

    #[test]
    fn the_selected_rail_button_does_not_change_under_hover() {
        // Consistent with `material::draw_surface`'s own rule (suppressed for `style.selected`), which every other
        // button in the app already follows: a selected / toggled-on control shows no extra hover wash.
        let p = preset_palette(0);
        let rect = Rect::new(0.0, 0.0, 44.0, 400.0);
        let b = button_rect(0);
        let hover = (b.x + 4.0, b.y + 4.0);
        let (base, hovered) = render_pair(44, 400, hover, |c, hp| {
            draw_rail_ex(c, &p, rect, Some(RAIL_PAGES[0]), hp);
        });
        assert!(
            !differs_in(&base, &hovered, b),
            "the already-selected rail button must look the same whether or not the pointer rests on it"
        );
    }
}

mod browser_chips {
    use super::*;
    use yamaar_ui::browser::{BrowserLayout, BrowserState};
    use yamaar_ui::sidebar::draw_side_browser_ex;

    #[test]
    fn a_category_chip_hovers() {
        let p = preset_palette(0);
        let Some(f) = UiFonts::load() else { return };
        let t = yamaar_ui::palette::ThemeState::default();
        let area = Rect::new(0.0, 0.0, 320.0, 500.0);
        let st = BrowserState::default();
        let lay = BrowserLayout::new(area, st.open);
        let chip = lay.chips[0];
        let hover = (chip.x + 6.0, chip.y + 6.0);
        let (base, hovered) = render_pair(320, 500, hover, |c, hp| {
            draw_side_browser_ex(c, &p, &t, &f, area, &st, hp);
        });
        assert!(
            differs_in(&base, &hovered, chip),
            "a Browser category chip must show hover feedback"
        );
    }
}

mod piano_roll {
    use super::*;
    use yamaar_ui::pianoroll::{draw_piano_roll_ex, TbItem};
    use yamaar_ui::studio::{demo_state, piano_roll_state};

    #[test]
    fn a_toolbar_tool_button_hovers() {
        let p = preset_palette(0);
        let Some(f) = UiFonts::load() else { return };
        let st = piano_roll_state(&demo_state());
        let area = Rect::new(0.0, 0.0, 1200.0, 400.0);
        let r = yamaar_ui::pianoroll::toolbar_rect(TbItem::Tool(1));
        let hover = (r.x + 4.0, r.y + 4.0);
        let (base, hovered) = render_pair(1200, 400, hover, |c, hp| {
            draw_piano_roll_ex(c, &p, &f, area, &st, hp);
        });
        assert!(
            differs_in(&base, &hovered, r),
            "a Piano Roll toolbar tool button must show hover feedback"
        );
    }
}

mod audio_editor {
    use super::*;
    use yamaar_ui::audioeditor::{draw_audio_editor_ex, AudioEditorState};
    use yamaar_ui::audiolayout::LItem;

    const W: f32 = 1400.0;
    const H: f32 = 500.0;

    fn state() -> AudioEditorState {
        AudioEditorState {
            zone: (W, H),
            can_undo: true,
            inspector_tab: 0,
            ..Default::default()
        }
    }

    #[test]
    fn a_toolbar_icon_button_hovers() {
        let p = preset_palette(0);
        let Some(f) = UiFonts::load() else { return };
        let st = state();
        let l = st.layout();
        let ir = l.item(LItem::Undo);
        let r = Rect::new(ir.x as f32, ir.y as f32, ir.w as f32, ir.h as f32);
        assert!(r.w > 0.0, "Undo must be shown at this size");
        let hover = (r.x + 3.0, r.y + 3.0);
        let area = Rect::new(0.0, 0.0, W, H);
        let (base, hovered) = render_pair(W as u32, H as u32, hover, |c, hp| {
            draw_audio_editor_ex(c, &p, &f, area, &st, hp);
        });
        assert!(
            differs_in(&base, &hovered, r),
            "the Audio Editor toolbar's Undo button must show hover feedback"
        );
    }

    #[test]
    fn a_non_selected_inspector_tab_hovers() {
        let p = preset_palette(0);
        let Some(f) = UiFonts::load() else { return };
        let st = state();
        let l = st.layout();
        assert!(
            l.inspector_column,
            "this width must show the inspector column"
        );
        let ir = l.inspector;
        assert_eq!(
            st.inspector_tab, 0,
            "tab 0 is selected; test an unselected one"
        );
        let tw = ir.w as f32 / 6.0;
        let tab = Rect::new(ir.x as f32 + 2.0 * tw, ir.y as f32, tw, 25.0);
        let hover = (tab.x + 4.0, tab.y + 4.0);
        let area = Rect::new(0.0, 0.0, W, H);
        let (base, hovered) = render_pair(W as u32, H as u32, hover, |c, hp| {
            draw_audio_editor_ex(c, &p, &f, area, &st, hp);
        });
        assert!(
            differs_in(&base, &hovered, tab),
            "a non-selected inspector tab must show a bare hover wash"
        );
    }
}

mod device {
    use super::*;
    use yamaar_ui::device::{
        add_button, draw_device_full, draw_device_rows_ex, row_rects_at, DeviceRow,
    };

    const W: f32 = 1200.0;
    const H: f32 = 400.0;

    fn row(can_up: bool) -> DeviceRow {
        DeviceRow {
            name: "Reverb".into(),
            kind_text: "VST3".into(),
            power: true,
            bypassed: false,
            can_up,
            can_down: true,
            expanded: false,
            detail: String::new(),
            processing: false,
        }
    }

    #[test]
    fn the_add_effect_button_hovers() {
        let p = preset_palette(0);
        let Some(f) = UiFonts::load() else { return };
        let area = Rect::new(0.0, 0.0, W, H);
        let add = add_button(W);
        let hover = (add.x + 6.0, add.y + 4.0);
        let (base, hovered) = render_pair(W as u32, H as u32, hover, |c, hp| {
            draw_device_full(
                c,
                &p,
                &f,
                area,
                "Bass",
                "VST3 instrument",
                "Output: Master",
                hp,
            );
        });
        assert!(
            differs_in(&base, &hovered, add),
            "the Device tab's \"+ Add Effect\" button must show hover feedback"
        );
    }

    #[test]
    fn a_row_bypass_button_hovers() {
        // Not the Power button: it is "on" by default, and (like every other button in the app, consistent with
        // `material::draw_surface` suppressing the wash for a selected / toggled-on control) an "on" icon button
        // shows no extra hover wash. Bypass defaults to "off", so it is the one that visibly lights up here.
        let p = preset_palette(0);
        let Some(f) = UiFonts::load() else { return };
        let area = Rect::new(0.0, 0.0, W, H);
        let rows = vec![row(true)];
        let g = &row_rects_at(W, &[false], 0.0)[0];
        let r = g.bypass;
        let hover = (r.x + 3.0, r.y + 3.0);
        let (base, hovered) = render_pair(W as u32, H as u32, hover, |c, hp| {
            draw_device_rows_ex(c, &p, &f, area, &rows, 0.0, hp);
        });
        assert!(
            differs_in(&base, &hovered, r),
            "a Device row's Bypass button must show hover feedback"
        );
    }

    #[test]
    fn a_disabled_row_control_never_hovers() {
        let p = preset_palette(0);
        let Some(f) = UiFonts::load() else { return };
        let area = Rect::new(0.0, 0.0, W, H);
        let rows = vec![row(false)]; // can_up: false -> the Up control is disabled
        let g = &row_rects_at(W, &[false], 0.0)[0];
        let r = g.up;
        let hover = (r.x + 3.0, r.y + 3.0);
        let (base, hovered) = render_pair(W as u32, H as u32, hover, |c, hp| {
            draw_device_rows_ex(c, &p, &f, area, &rows, 0.0, hp);
        });
        assert!(
            !differs_in(&base, &hovered, r),
            "a disabled Device row control must look the same whether or not the pointer rests on it"
        );
    }
}

mod plugins {
    use super::*;
    use yamaar_ui::plugins::{
        add_button, card_rects_at, draw_plugins_chain_ex, draw_plugins_page_ex, ChainCard,
    };

    const W: f32 = 1200.0;
    const H: f32 = 400.0;

    fn card() -> ChainCard {
        ChainCard {
            name: "Reverb".into(),
            sub: "VST3 - effect".into(),
            tag: "reverb".into(),
            power: true,
            bypassed: false,
            processing: false,
            selected: false,
        }
    }

    #[test]
    fn the_add_plugin_button_hovers() {
        let p = preset_palette(0);
        let Some(f) = UiFonts::load() else { return };
        let area = Rect::new(0.0, 0.0, W, H);
        let btn = add_button();
        let hover = (btn.x + 6.0, btn.y + 4.0);
        let (base, hovered) = render_pair(W as u32, H as u32, hover, |c, hp| {
            draw_plugins_page_ex(c, &p, &f, area, "Bass", 0, hp);
        });
        assert!(
            differs_in(&base, &hovered, btn),
            "the Plugins tab's \"+ Add Plugin\" button must show hover feedback"
        );
    }

    #[test]
    fn a_chain_card_bypass_button_hovers() {
        let p = preset_palette(0);
        let Some(f) = UiFonts::load() else { return };
        let area = Rect::new(0.0, 0.0, W, H);
        let cards = vec![card()];
        let g = &card_rects_at(1, 0.0)[0];
        let r = g.bypass;
        let hover = (r.x + area.x + 3.0, r.y + area.y + 3.0);
        let (base, hovered) = render_pair(W as u32, H as u32, hover, |c, hp| {
            draw_plugins_chain_ex(c, &p, &f, area, &cards, None, 0.0, hp);
        });
        assert!(
            differs_in(
                &base,
                &hovered,
                Rect::new(r.x + area.x, r.y + area.y, r.w, r.h)
            ),
            "a Plugins chain card's Bypass button must show hover feedback"
        );
    }
}

mod beat_station {
    use super::*;
    use yamaar_ui::beatstation::draw_beat_station_ex;
    use yamaar_ui::studio::{beat_station_view, demo_state};

    const W: f32 = 1200.0;
    const H: f32 = 400.0;

    #[test]
    fn a_picker_icon_button_hovers() {
        let p = preset_palette(0);
        let Some(f) = UiFonts::load() else { return };
        let area = Rect::new(0.0, 0.0, W, H);
        let st = beat_station_view(&demo_state());
        // the Duplicate icon button in `draw_picker`'s right-hand controls
        let r = Rect::new(901.0, 5.0, 26.0, 26.0);
        let hover = (r.x + 4.0, r.y + 4.0);
        let (base, hovered) = render_pair(W as u32, H as u32, hover, |c, hp| {
            draw_beat_station_ex(c, &p, &f, area, &st, hp);
        });
        assert!(
            differs_in(&base, &hovered, r),
            "a Beat Station picker icon button must show hover feedback"
        );
    }

    #[test]
    fn a_channel_row_mute_button_hovers() {
        let p = preset_palette(0);
        let Some(f) = UiFonts::load() else { return };
        let area = Rect::new(0.0, 0.0, W, H);
        let st = beat_station_view(&demo_state());
        assert!(!st.channels.is_empty(), "the demo rack has channels");
        // `draw_row`'s "M" button, row 0 (`PICKER_H` = 46.0, `ROW_H` = 24.0, see `beatstation.rs`).
        let picker_h = 46.0;
        let r = Rect::new(186.0, picker_h + 4.0, 20.0, 20.0);
        let hover = (r.x + 3.0, r.y + 3.0);
        let (base, hovered) = render_pair(W as u32, H as u32, hover, |c, hp| {
            draw_beat_station_ex(c, &p, &f, area, &st, hp);
        });
        assert!(
            differs_in(&base, &hovered, r),
            "a Beat Station channel row's Mute button must show hover feedback"
        );
    }
}

mod settings_page {
    use super::*;
    use yamaar_ui::settings::draw::draw_settings_panel;
    use yamaar_ui::settings::layout::Ctl;
    use yamaar_ui::settings::state::{Flavour, SettingsState};

    const W: f32 = 700.0;
    const H: f32 = 700.0;

    #[test]
    fn the_tooltips_toggle_hovers() {
        let p = preset_palette(0);
        let Some(f) = UiFonts::load() else { return };
        let st = SettingsState::new(Flavour::Sidebar); // opens on General
        let panel = Rect::new(0.0, 0.0, W, H);
        let lay = draw_settings_panel(
            &mut Canvas::new(W as u32, H as u32, 1.0),
            &p,
            &f,
            panel,
            &st,
            0,
            None,
        );
        let r = lay
            .control_rect(Ctl::Tooltips)
            .expect("the General page shows the Tooltips toggle");
        let hover = (r.x + 4.0, r.y + 4.0);
        let (base, hovered) = render_pair(W as u32, H as u32, hover, |c, hp| {
            draw_settings_panel(c, &p, &f, panel, &st, 0, hp);
        });
        assert!(
            differs_in(&base, &hovered, r),
            "the Settings General page's Tooltips toggle must show hover feedback"
        );
    }
}

mod render_page {
    use super::*;
    use yamaar_ui::render_page::draw::draw_render_window;
    use yamaar_ui::render_page::layout::RCtl;
    use yamaar_ui::render_page::state::RenderState;

    const W: f32 = 900.0;
    const H: f32 = 910.0;

    #[test]
    fn the_render_button_hovers() {
        let p = preset_palette(0);
        let Some(f) = UiFonts::load() else { return };
        let st = RenderState::new("Neon Skyline");
        let lay = draw_render_window(
            &mut Canvas::new(W as u32, H as u32, 1.0),
            &p,
            &f,
            W,
            H,
            &st,
            None,
        );
        let r = lay
            .control_rect(RCtl::Render)
            .expect("the Render window shows the Render button");
        let hover = (r.x + 6.0, r.y + 4.0);
        let (base, hovered) = render_pair(W as u32, H as u32, hover, |c, hp| {
            draw_render_window(c, &p, &f, W, H, &st, hp);
        });
        assert!(
            differs_in(&base, &hovered, r),
            "the Render window's Render button must show hover feedback"
        );
    }
}

mod notes_panel {
    use super::*;
    use yamaar_ui::notes::draw_notes_panel_ex;
    use yamaar_ui::studio::demo_state;

    const W: f32 = 500.0;
    const H: f32 = 500.0;

    #[test]
    fn the_close_button_hovers() {
        let p = preset_palette(0);
        let Some(f) = UiFonts::load() else { return };
        let st = demo_state().notes;
        let region = Rect::new(0.0, 0.0, W, H);
        let g = st.geometry(region);
        let r = g.close;
        let hover = (r.x + 4.0, r.y + 4.0);
        let (base, hovered) = render_pair(W as u32, H as u32, hover, |c, hp| {
            draw_notes_panel_ex(c, &p, &f, &g, &st, 0.0, hp);
        });
        assert!(
            differs_in(&base, &hovered, r),
            "the Notes panel's Close button must show hover feedback"
        );
    }

    #[test]
    fn a_disabled_undo_button_never_hovers() {
        let p = preset_palette(0);
        let Some(f) = UiFonts::load() else { return };
        let st = demo_state().notes;
        assert!(
            !st.area.can_undo(),
            "a freshly loaded notes panel has nothing to undo"
        );
        let region = Rect::new(0.0, 0.0, W, H);
        let g = st.geometry(region);
        let r = g.undo;
        let hover = (r.x + 4.0, r.y + 4.0);
        let (base, hovered) = render_pair(W as u32, H as u32, hover, |c, hp| {
            draw_notes_panel_ex(c, &p, &f, &g, &st, 0.0, hp);
        });
        assert!(
            !differs_in(&base, &hovered, r),
            "a disabled Undo button must look the same whether or not the pointer rests on it"
        );
    }
}

/// End-to-end: the real shell, panel-switching and mouse-exit, for one of the newly-fixed sidebar pages (the
/// categories `hover_feedback_shell.rs` already proves this mechanism for do not reach the sidebar's own pages).
mod shell_level {
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::time::Duration;
    use yamaar_app::gui::studio_shell::StudioShell;

    fn shell() -> StudioShell {
        static N: AtomicUsize = AtomicUsize::new(0);
        let dir = std::env::temp_dir().join(format!(
            "yamaar-hovercov2-{}-{}",
            N.fetch_add(1, Ordering::Relaxed),
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let p = yamaar_app::templates::build("Beat Making", 120.0, 4);
        let path = dir.join("song.json");
        std::fs::write(&path, yamaar_project::write_project_string(&p)).unwrap();
        let mut sh = StudioShell::headless(1480, 900).expect("a system font");
        sh.load_project(path.to_str().unwrap(), true).unwrap();
        sh.pump(Some(Duration::ZERO));
        sh
    }

    fn px(sh: &mut StudioShell, at: (f32, f32)) -> u32 {
        sh.render();
        sh.canvas.pixmap().get(at.0 as u32, at.1 as u32)
    }

    #[test]
    fn the_sidebar_rail_hovers_through_the_real_shell_and_clears_on_mouse_exit() {
        let mut sh = shell();
        // Rail button index 1 (Browser, index 0, is already selected by default and so shows no extra hover wash,
        // like every other "on"/selected control in the app). The side area starts at y = 52, below the header
        // (`studio::draw::draw_studio`'s `side` rect); each rail button is 38 px apart.
        let pt = (5.0 + 4.0, 52.0 + 6.0 + 38.0 + 4.0);
        let baseline = px(&mut sh, pt);
        sh.app.mouse_move(pt.0, pt.1);
        let hovered = px(&mut sh, pt);
        assert_ne!(
            baseline, hovered,
            "the Browser rail button must light up the instant the pointer is over it"
        );
        sh.app.tip_leave();
        assert_eq!(
            px(&mut sh, pt),
            baseline,
            "the pointer leaving the window must clear the rail button's hover highlight"
        );
    }

    #[test]
    fn switching_the_sidebar_to_settings_does_not_leave_a_stuck_highlight_on_the_browser_page() {
        let mut sh = shell();
        let pt = (5.0 + 4.0, 52.0 + 6.0 + 38.0 + 4.0);
        sh.app.mouse_move(pt.0, pt.1);
        let on_browser = px(&mut sh, pt);
        // The rail itself is shared between pages, so switching pages and hovering the same rail slot must still
        // show a consistent (non-stuck) highlight rather than one left over from a previous frame's pointer state.
        sh.app.studio.sidebar_page = yamaar_ui::sidebar::Page::Setting;
        sh.app.mouse_move(pt.0, pt.1);
        let on_settings = px(&mut sh, pt);
        assert_eq!(
            on_browser, on_settings,
            "the same rail slot must look the same under hover on both pages"
        );
    }
}
