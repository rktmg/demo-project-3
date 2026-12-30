//! Painter of the Settings page of the Sidebar (`SettingsPanel` + `FormPanel` + the look-and-feel controls). Uses the
//! shared painters (`lookandfeel`, `controls`) so the controls look like every other control of the program.

use super::keyboard::{ComputerKeyboard, LAYOUT_NAMES};
use super::layout::{compute_panel, Ctl, Item, PanelLayout, Placed, RAIL_W, SCROLLBAR_W, TITLE_H};
use super::shortcuts::ALL_COMMANDS;
use super::state::SettingsState;
use crate::controls::{draw_combo, draw_text_button};
use crate::dashboard::kit::ellipsis;
use crate::glyphs::point_hovers;
use crate::lcd::{draw_text, Justify, UiFonts};
use crate::lookandfeel::{draw_linear_slider_h, draw_scrollbar, draw_toggle_button};
use crate::palette::{radius, Palette, PRESET_NAMES};
use crate::pianoroll::note_name;
use crate::sidebar::{draw_rail_ex, Page};
use yamaar_gfx::{Canvas, Color, Rect};

/// The list under the shortcut rows: font size 12, at most as many lines as fit.
const LIST_PX: f32 = 12.0;

pub(crate) fn wrap(f: &UiFonts, text: &str, size: f32, width: f32) -> Vec<String> {
    let mut lines = Vec::new();
    for para in text.split('\n') {
        let mut cur = String::new();
        for word in para.split(' ') {
            let trial = if cur.is_empty() {
                word.to_string()
            } else {
                format!("{cur} {word}")
            };
            if !cur.is_empty() && f.regular.text_width(&trial, size) > width {
                lines.push(std::mem::take(&mut cur));
                cur = word.to_string();
            } else {
                cur = trial;
            }
        }
        lines.push(cur);
    }
    lines
}

pub(crate) fn draw_wrapped(
    c: &mut Canvas,
    f: &UiFonts,
    text: &str,
    r: Rect,
    size: f32,
    col: Color,
) {
    let line_h = size + 3.0;
    for (i, l) in wrap(f, text, size, r.w).iter().enumerate() {
        let y = r.y + i as f32 * line_h;
        if y + line_h > r.bottom() + 0.5 {
            break;
        }
        draw_text(
            c,
            &f.regular,
            l,
            Rect::new(r.x, y, r.w, line_h),
            size,
            Justify::Left,
            col,
        );
    }
}

/// Slider with a text box: the slider takes the width left of (or right of) the box.
fn draw_slider_row(
    c: &mut Canvas,
    p: &Palette,
    f: &UiFonts,
    r: Rect,
    box_w: f32,
    value_text: &str,
    fraction: f32,
    enabled: bool,
) {
    let track = Rect::new(r.x, r.y, (r.w - box_w).max(10.0), r.h);
    let inset = Rect::new(track.x + 6.0, track.y, track.w - 12.0, track.h);
    draw_linear_slider_h(
        c,
        p,
        inset,
        inset.x + inset.w * fraction.clamp(0.0, 1.0),
        false,
        enabled,
    );
    let bx = Rect::new(track.right(), r.y + (r.h - 22.0) * 0.5, box_w, 22.0);
    draw_text(
        c,
        &f.regular,
        value_text,
        bx,
        12.0,
        Justify::Centre,
        if enabled { p.text } else { p.text_dim },
    );
}

/// The slider thumb position (0..1) of a mouse x inside the slider control `r` (`box_w` text box on the right).
pub fn slider_fraction(r: Rect, box_w: f32, x: f32) -> f32 {
    let track = Rect::new(r.x + 6.0, r.y, (r.w - box_w).max(10.0) - 12.0, r.h);
    ((x - track.x) / track.w).clamp(0.0, 1.0)
}

/// The value box, the `-` button and the `+` button of the recording offset control (`Slider::IncDecButtons`, text box
/// on the left, 90 px wide).
pub fn offset_parts(r: Rect) -> (Rect, Rect, Rect) {
    let y = r.y + (r.h - 22.0) * 0.5;
    let value = Rect::new(r.x, y, 90.0, 22.0);
    let dec = Rect::new(value.right() + 4.0, y, 26.0, 22.0);
    let inc = Rect::new(dec.right() + 2.0, y, 26.0, 22.0);
    (value, dec, inc)
}

/// The recording offset range of the page, in samples.
pub const OFFSET_LIMIT: i32 = 10_000;

pub const SCALE_BOX_W: f32 = 60.0;
pub const KB_BOX_W: f32 = 40.0;

fn key_map(c: &mut Canvas, p: &Palette, f: &UiFonts, r: Rect, kb: &ComputerKeyboard) {
    const LOWER: &str = "ZSXDCVGBHNJM";
    const UPPER: &str = "Q2W3ER5T6Y7U";
    const NOTES: [&str; 12] = [
        "C", "C#", "D", "D#", "E", "F", "F#", "G", "G#", "A", "A#", "B",
    ];
    let low = kb.lowest_pitch();
    let lit: Vec<i32> = kb.held_pitches().iter().map(|pt| pt - low).collect();
    let area = r.inflate(-4.0);
    let kw = area.w / 12.0;
    let upper_h = area.h * 0.5 - 2.0;
    for row in 0..2 {
        let (y, h) = if row == 0 {
            (area.y, upper_h)
        } else {
            (area.y + upper_h + 4.0, area.h - upper_h - 4.0)
        };
        let letters: Vec<char> = if row == 0 { UPPER } else { LOWER }.chars().collect();
        for i in 0..12 {
            let black = NOTES[i].contains('#');
            let k = Rect::new(area.x + kw * i as f32, y, kw - 2.0, h);
            let on = lit.contains(&(if row == 0 { 12 + i as i32 } else { i as i32 }));
            let fill = if on {
                p.accent
            } else if black {
                p.surface()
            } else {
                p.panel_sunken
            };
            c.fill_rounded_rect(k, radius::for_rect(k), fill);
            c.stroke_rounded_rect_on_edge(k, radius::for_rect(k), 1.0, p.border);
            draw_text(
                c,
                &f.bold,
                &letters[i].to_string(),
                Rect::new(k.x, k.y, k.w, k.h * 0.6),
                12.0,
                Justify::Centre,
                p.text,
            );
            draw_text(
                c,
                &f.regular,
                NOTES[i],
                Rect::new(k.x, k.y + k.h * 0.6, k.w, k.h * 0.4),
                9.5,
                Justify::Centre,
                p.text_dim,
            );
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn draw_item(
    c: &mut Canvas,
    p: &Palette,
    f: &UiFonts,
    st: &SettingsState,
    theme_preset: usize,
    it: &Placed,
    hover_pos: Option<(f32, f32)>,
) {
    let r = it.rect;
    match &it.item {
        Item::Heading(t) => draw_text(c, &f.regular, t, r, 12.0, Justify::Left, p.accent),
        Item::Label(t) => draw_text(c, &f.regular, t, r, 12.0, Justify::Left, p.text_dim),
        Item::Text(t, size) => {
            let text = if t.is_empty() {
                // the Computer MIDI keyboard status line
                let low = st.keyboard.lowest_pitch().clamp(0, 127);
                format!(
                    "{}  Lowest key (Z) = {}.",
                    st.keyboard.status(),
                    note_name(low)
                )
            } else {
                t.clone()
            };
            draw_wrapped(c, f, &text, r, *size, p.text_dim);
        }
        Item::KeyMap => key_map(c, p, f, r, &st.keyboard),
        Item::ShortcutName(i) => {
            // a name that has no room (narrow sidebar) is cut off, never drawn over the key button
            c.save();
            c.clip_rect(r);
            draw_text(
                c,
                &f.regular,
                ALL_COMMANDS[*i].label(),
                r,
                12.5,
                Justify::Left,
                p.text,
            );
            c.restore();
        }
        Item::Message => draw_wrapped(c, f, &st.message, r, 11.5, p.text_dim),
        Item::KeyList => {
            c.fill_rounded_rect(r, radius::for_rect(r), p.panel_sunken);
            c.stroke_rounded_rect_on_edge(r, radius::for_rect(r), 1.0, p.border);
            c.save();
            c.clip_rect(r.inflate(-2.0));
            draw_wrapped(c, f, &st.shortcuts_text(), r.inflate(-5.0), LIST_PX, p.text);
            c.restore();
        }
        Item::Control(ctl) => match ctl {
            Ctl::SectionMenu => {}
            Ctl::ScaleSlider => {
                let (lo, hi) = (75.0, st.scale_max_slider() as f32);
                let frac = (st.scale_value() as f32 - lo) / (hi - lo);
                draw_slider_row(
                    c,
                    p,
                    f,
                    r,
                    SCALE_BOX_W,
                    &format!("{} %", st.scale_value()),
                    frac,
                    !st.zoom_automatic,
                );
            }
            Ctl::AutoScale => draw_toggle_button(
                c,
                p,
                f,
                r,
                "Automatic (recommended)",
                st.zoom_automatic,
                true,
                point_hovers(hover_pos, r, true),
            ),
            Ctl::ThemeMenu => {
                let name = match &st.saved_theme {
                    // a name of the user's own may be longer than the box
                    Some(n) => ellipsis(&f.regular, n, r.w - r.h - 1.0, (r.h * 0.85).min(16.0)),
                    None => PRESET_NAMES[theme_preset.min(PRESET_NAMES.len() - 1)].to_string(),
                };
                draw_combo(c, p, f, r, &name, false, true)
            }
            Ctl::ShortcutKey(i) => {
                let cmd = ALL_COMMANDS[*i];
                let capturing = st.capturing == Some(cmd);
                let label = if capturing {
                    "Press a key...  (Esc cancels)".to_string()
                } else {
                    st.shortcuts
                        .keys(cmd)
                        .iter()
                        .take(2)
                        .map(|k| k.display())
                        .collect::<Vec<_>>()
                        .join("  /  ")
                };
                draw_text_button(
                    c,
                    p,
                    f,
                    r,
                    &label,
                    capturing,
                    p.accent,
                    point_hovers(hover_pos, r, true),
                    false,
                    true,
                );
            }
            Ctl::ShortcutReset(i) => {
                let enabled = !st.shortcuts.is_default(ALL_COMMANDS[*i]);
                draw_text_button(
                    c,
                    p,
                    f,
                    r,
                    "Reset",
                    false,
                    p.accent,
                    point_hovers(hover_pos, r, enabled),
                    false,
                    enabled,
                )
            }
            Ctl::ResetAll => {
                let enabled = st.shortcuts.has_overrides();
                draw_text_button(
                    c,
                    p,
                    f,
                    r,
                    "Reset all to defaults",
                    false,
                    p.accent,
                    point_hovers(hover_pos, r, enabled),
                    false,
                    enabled,
                )
            }
            Ctl::Tooltips => draw_toggle_button(
                c,
                p,
                f,
                r,
                "Show tooltips",
                st.show_tooltips,
                true,
                point_hovers(hover_pos, r, true),
            ),
            Ctl::PluginTab => draw_combo(c, p, f, r, st.plugins.tab_name(), false, true),
            Ctl::PluginFilter => draw_combo(c, p, f, r, st.plugins.view_name(), false, true),
            Ctl::PluginSearch => plugin_field(
                c,
                p,
                f,
                r,
                &st.plugins.search,
                "Search plugins",
                st.plugins.search_focus,
            ),
            Ctl::PluginFolderField => plugin_field(
                c,
                p,
                f,
                r,
                &st.plugins.folder_text,
                "Folder path",
                st.plugins.folder_focus,
            ),
            Ctl::PluginRow(i) => {
                if let Some(row) = st.plugins.rows.get(*i) {
                    let sel = st.plugins.selected.as_deref() == Some(row.key.as_str());
                    if sel {
                        c.fill_rounded_rect(r, radius::for_rect(r), p.accent.with_alpha_f(0.22));
                    }
                    // favourite star: filled circle = favourite, ring = not
                    let (cx, cy) = (r.x + 10.0, r.y + r.h * 0.5);
                    if row.favorite {
                        c.fill_circle(yamaar_gfx::Point::new(cx, cy), 4.5, p.accent);
                    } else {
                        c.fill_circle(
                            yamaar_gfx::Point::new(cx, cy),
                            4.5,
                            p.text_dim.with_alpha_f(0.6),
                        );
                        c.fill_circle(yamaar_gfx::Point::new(cx, cy), 3.0, p.panel_sunken);
                    }
                    let tag = if !row.enabled {
                        "disabled".to_string()
                    } else if !row.usable {
                        "not usable".to_string()
                    } else {
                        String::new()
                    };
                    let tag_w = if tag.is_empty() { 0.0 } else { 62.0 };
                    c.save();
                    c.clip_rect(r);
                    draw_text(
                        c,
                        &f.regular,
                        &row.name,
                        Rect::new(r.x + 22.0, r.y, r.w - 26.0 - tag_w, r.h),
                        12.0,
                        Justify::Left,
                        if row.enabled { p.text } else { p.text_dim },
                    );
                    if !tag.is_empty() {
                        draw_text(
                            c,
                            &f.regular,
                            &tag,
                            Rect::new(r.right() - tag_w - 4.0, r.y, tag_w, r.h),
                            10.5,
                            Justify::Right,
                            p.text_dim,
                        );
                    }
                    c.restore();
                }
            }
            Ctl::PluginFav => {
                let row = st.plugins.selected_row();
                let label = if row.is_some_and(|r| r.favorite) {
                    "Remove from favorites"
                } else {
                    "Add to favorites"
                };
                let enabled = row.is_some();
                draw_text_button(
                    c,
                    p,
                    f,
                    r,
                    label,
                    false,
                    p.accent,
                    point_hovers(hover_pos, r, enabled),
                    false,
                    enabled,
                );
            }
            Ctl::PluginEnable => {
                let row = st.plugins.selected_row();
                let label = if row.is_some_and(|r| !r.enabled) {
                    "Enable plugin"
                } else {
                    "Disable plugin"
                };
                let enabled = row.is_some();
                draw_text_button(
                    c,
                    p,
                    f,
                    r,
                    label,
                    false,
                    p.accent,
                    point_hovers(hover_pos, r, enabled),
                    false,
                    enabled,
                );
            }
            Ctl::PluginScan => {
                let enabled = st.plugins.can_scan && !st.plugins.scan.running;
                draw_text_button(
                    c,
                    p,
                    f,
                    r,
                    "Scan for new plugins",
                    false,
                    p.accent,
                    point_hovers(hover_pos, r, enabled),
                    false,
                    enabled,
                )
            }
            Ctl::PluginRescan => {
                let enabled = st.plugins.can_scan && !st.plugins.scan.running;
                draw_text_button(
                    c,
                    p,
                    f,
                    r,
                    "Full rescan",
                    false,
                    p.accent,
                    point_hovers(hover_pos, r, enabled),
                    false,
                    enabled,
                )
            }
            Ctl::PluginCancel => draw_text_button(
                c,
                p,
                f,
                r,
                "Cancel scan",
                false,
                p.accent,
                point_hovers(hover_pos, r, true),
                false,
                true,
            ),
            Ctl::PluginFolder(i) => {
                if let Some((path, custom)) = st.plugins.folders.get(*i) {
                    if st.plugins.folder_sel == Some(*i) {
                        c.fill_rounded_rect(r, radius::for_rect(r), p.accent.with_alpha_f(0.22));
                    }
                    let label = if *custom {
                        format!("{path}  (added)")
                    } else {
                        path.clone()
                    };
                    c.save();
                    c.clip_rect(r);
                    draw_text(
                        c,
                        &f.regular,
                        &label,
                        r.inflate(-3.0),
                        11.0,
                        Justify::Left,
                        p.text,
                    );
                    c.restore();
                }
            }
            Ctl::PluginAddFolder => {
                let enabled = !st.plugins.folder_text.trim().is_empty();
                draw_text_button(
                    c,
                    p,
                    f,
                    r,
                    "Add folder",
                    false,
                    p.accent,
                    point_hovers(hover_pos, r, enabled),
                    false,
                    enabled,
                )
            }
            Ctl::PluginBrowse => {
                let enabled = st.plugins.browse_available && !st.plugins.browse_open;
                draw_text_button(
                    c,
                    p,
                    f,
                    r,
                    "Browse...",
                    false,
                    p.accent,
                    point_hovers(hover_pos, r, enabled),
                    false,
                    enabled,
                )
            }
            Ctl::PluginRemoveFolder => {
                let enabled = st
                    .plugins
                    .folder_sel
                    .and_then(|i| st.plugins.folders.get(i))
                    .is_some_and(|(_, custom)| *custom);
                draw_text_button(
                    c,
                    p,
                    f,
                    r,
                    "Remove selected folder",
                    false,
                    p.accent,
                    point_hovers(hover_pos, r, enabled),
                    false,
                    enabled,
                )
            }
            Ctl::Language => draw_combo(c, p, f, r, &st.language_name(), false, true),
            Ctl::AutoSave => draw_toggle_button(
                c,
                p,
                f,
                r,
                "Auto-save recovery copies",
                st.auto_save,
                true,
                point_hovers(hover_pos, r, true),
            ),
            Ctl::AutoSaveInterval => draw_combo(
                c,
                p,
                f,
                r,
                &interval_name(st.auto_save_secs),
                false,
                st.auto_save,
            ),
            Ctl::Backups => draw_toggle_button(
                c,
                p,
                f,
                r,
                "Keep a backup (.bak) when saving",
                st.keep_backups,
                true,
                point_hovers(hover_pos, r, true),
            ),
            Ctl::TestTone => draw_text_button(
                c,
                p,
                f,
                r,
                "Play test tone",
                false,
                p.accent,
                point_hovers(hover_pos, r, true),
                false,
                true,
            ),
            Ctl::KbEnable => draw_toggle_button(
                c,
                p,
                f,
                r,
                "Enable computer keyboard as MIDI input",
                st.keyboard.enabled(),
                true,
                point_hovers(hover_pos, r, true),
            ),
            Ctl::KbLayoutMenu => draw_combo(
                c,
                p,
                f,
                r,
                LAYOUT_NAMES[st.keyboard.layout().index()],
                false,
                true,
            ),
            Ctl::AudioDriver => draw_combo(c, p, f, r, &st.audio.driver, false, false),
            Ctl::AudioOutput => draw_combo(c, p, f, r, &st.audio.output_name(), false, true),
            Ctl::AudioInput => draw_combo(c, p, f, r, &st.audio.input_name(), false, true),
            Ctl::AudioRate => draw_combo(
                c,
                p,
                f,
                r,
                &st.audio.rate_name(),
                false,
                !st.audio.rates.is_empty(),
            ),
            Ctl::AudioBuffer => draw_combo(
                c,
                p,
                f,
                r,
                &st.audio.buffer_name(),
                false,
                !st.audio.buffers.is_empty(),
            ),
            Ctl::AudioOffset => {
                let (value, dec, inc) = offset_parts(r);
                draw_text(
                    c,
                    &f.regular,
                    &st.audio.rec_offset.to_string(),
                    value,
                    12.0,
                    Justify::Centre,
                    p.text,
                );
                for (b, label) in [(dec, "-"), (inc, "+")] {
                    draw_text_button(
                        c,
                        p,
                        f,
                        b,
                        label,
                        false,
                        p.accent,
                        point_hovers(hover_pos, b, st.audio.available),
                        false,
                        st.audio.available,
                    );
                }
            }
            Ctl::MidiInput(i) => {
                if let Some(row) = st.midi.inputs.get(*i) {
                    draw_toggle_button(
                        c,
                        p,
                        f,
                        r,
                        &row.label,
                        row.enabled,
                        row.selectable,
                        point_hovers(hover_pos, r, row.selectable),
                    );
                }
            }
            Ctl::MidiChannel => draw_combo(
                c,
                p,
                f,
                r,
                &st.midi.channel_name(),
                false,
                st.midi.available,
            ),
            Ctl::MidiClock => draw_toggle_button(
                c,
                p,
                f,
                r,
                "Send MIDI clock",
                st.midi.send_clock,
                st.midi.available,
                point_hovers(hover_pos, r, st.midi.available),
            ),
            Ctl::MidiThru => draw_toggle_button(
                c,
                p,
                f,
                r,
                "MIDI thru (forward input to outputs)",
                st.midi.thru,
                st.midi.available,
                point_hovers(hover_pos, r, st.midi.available),
            ),
            ctl @ (Ctl::AudioRefresh | Ctl::MidiRefresh) => draw_text_button(
                c,
                p,
                f,
                r,
                if *ctl == Ctl::AudioRefresh {
                    "Refresh device list"
                } else {
                    "Refresh"
                },
                false,
                p.accent,
                point_hovers(hover_pos, r, true),
                false,
                true,
            ),
            Ctl::KbOctave => draw_slider_row(
                c,
                p,
                f,
                r,
                KB_BOX_W,
                &st.keyboard.octave().to_string(),
                (st.keyboard.octave() + 3) as f32 / 6.0,
                true,
            ),
            Ctl::KbVelocity => draw_slider_row(
                c,
                p,
                f,
                r,
                KB_BOX_W,
                &st.keyboard.velocity().to_string(),
                (st.keyboard.velocity() - 1) as f32 / 126.0,
                true,
            ),
        },
    }
}

/// The whole Sidebar area while the Setting page is open: rail (Setting selected), title bar, section menu, page.
/// `hover_pos` is `StudioState::hover_pos` (window-space; `None` while the pointer is outside the window).
pub fn draw_settings_side(
    c: &mut Canvas,
    p: &Palette,
    f: &UiFonts,
    area: Rect,
    st: &SettingsState,
    theme_preset: usize,
    hover_pos: Option<(f32, f32)>,
) -> PanelLayout {
    draw_rail_ex(
        c,
        p,
        Rect::new(area.x, area.y, RAIL_W, area.h),
        Some(Page::Setting),
        hover_pos,
    );
    let panel = Rect::new(area.x + RAIL_W, area.y, area.w - RAIL_W, area.h);
    draw_settings_panel(c, p, f, panel, st, theme_preset, hover_pos)
}

/// The settings panel in `panel` (no rail): the Studio side panel uses it, and so does the Dashboard's embedded panel.
/// `hover_pos` is in the same coordinate space `panel` is given in (the Dashboard's embedded panel has no translate,
/// so its caller passes `None`: there is no live pointer to test there).
pub fn draw_settings_panel(
    c: &mut Canvas,
    p: &Palette,
    f: &UiFonts,
    panel: Rect,
    st: &SettingsState,
    theme_preset: usize,
    hover_pos: Option<(f32, f32)>,
) -> PanelLayout {
    c.fill_rect(panel, p.panel);
    draw_text(
        c,
        &f.bold,
        "SETTING",
        Rect::new(panel.x + 12.0, panel.y, panel.w - 24.0, 30.0),
        13.0,
        Justify::Left,
        p.text,
    );
    c.fill_rect(
        Rect::new(panel.x, panel.y + TITLE_H - 1.0, panel.w, 1.0),
        p.line(),
    );

    let lay = compute_panel(panel, st);
    draw_combo(c, p, f, lay.menu, st.section().name(), false, true);

    c.save();
    c.clip_rect(lay.body);
    for it in &lay.items {
        if it.rect.bottom() < lay.body.y || it.rect.y > lay.body.bottom() {
            continue;
        }
        draw_item(c, p, f, st, theme_preset, it, hover_pos);
    }
    c.restore();

    let max = lay.max_scroll();
    if max > 0.0 {
        let bar = Rect::new(
            lay.body.right() - SCROLLBAR_W,
            lay.body.y,
            SCROLLBAR_W,
            lay.body.h,
        );
        let size = (lay.body.h * lay.body.h / lay.content_h).clamp(24.0, lay.body.h);
        let start = (lay.body.h - size) * (st.scroll / max);
        draw_scrollbar(
            c,
            p,
            bar,
            true,
            start,
            size,
            point_hovers(hover_pos, bar, true),
            false,
        );
    }
    lay
}

/// "30 seconds", "1 minute", "5 minutes".
pub fn interval_name(secs: u32) -> String {
    match secs {
        s if s < 60 => format!("{s} seconds"),
        60 => "1 minute".into(),
        s if s % 60 == 0 => format!("{} minutes", s / 60),
        s => format!("{s} seconds"),
    }
}

/// The intervals the menu offers.
pub const AUTO_SAVE_CHOICES: [u32; 5] = [15, 30, 60, 120, 300];

/// A one-line text field: sunken box, the text (or a dim hint) and a caret while it has the keyboard.
fn plugin_field(
    c: &mut Canvas,
    p: &Palette,
    f: &UiFonts,
    r: Rect,
    text: &str,
    hint: &str,
    focus: bool,
) {
    c.fill_rounded_rect(r, radius::for_rect(r), p.panel_sunken);
    c.stroke_rounded_rect(
        r,
        radius::for_rect(r),
        if focus { 1.5 } else { 1.0 },
        if focus { p.accent } else { p.border },
    );
    let shown = if text.is_empty() && !focus {
        hint.to_string()
    } else if focus {
        format!("{text}|")
    } else {
        text.to_string()
    };
    c.save();
    c.clip_rect(r.inflate(-2.0));
    // a long path shows its end, where the typing is
    draw_text(
        c,
        &f.regular,
        &shown,
        Rect::new(r.x + 6.0, r.y, r.w - 12.0, r.h),
        12.0,
        if text.chars().count() > 24 {
            Justify::Right
        } else {
            Justify::Left
        },
        if text.is_empty() && !focus {
            p.text_dim
        } else {
            p.text
        },
    );
    c.restore();
}
