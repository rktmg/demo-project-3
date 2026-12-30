//! Geometry of the Settings panel, shared by the painter and the hit-testing. Follows the original: the Sidebar page
//! title bar (30 px + 1 px line), the section menu (28 px) with 8 px margins, `FormPanel` rows (stacked label above
//! control when narrower than 300 px, 8 px gaps) in a scrolling viewport, and the absolute Shortcuts page.

use super::shortcuts::ALL_COMMANDS;
use super::state::{Section, SettingsState};
use yamaar_gfx::Rect;

pub const RAIL_W: f32 = 44.0;
pub const TITLE_H: f32 = 31.0;
pub const SCROLLBAR_W: f32 = 10.0;

/// A control the user can operate.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Ctl {
    SectionMenu,
    ScaleSlider,
    AutoScale,
    ThemeMenu,
    ShortcutKey(usize),
    ShortcutReset(usize),
    ResetAll,
    KbEnable,
    KbLayoutMenu,
    KbOctave,
    KbVelocity,
    AudioDriver,
    AudioOutput,
    AudioInput,
    AudioRefresh,
    AudioRate,
    AudioBuffer,
    /// The recording offset: a value box with `-` / `+` buttons.
    AudioOffset,
    /// Audio: play a short tone on the output.
    TestTone,
    /// General: show tooltips.
    Tooltips,
    /// General: keep a `.bak` of the previous project file when saving.
    Backups,
    AutoSave,
    AutoSaveInterval,
    Language,
    MidiInput(usize),
    MidiRefresh,
    MidiChannel,
    MidiClock,
    MidiThru,
    /// Plugin management: Instruments / Effects, the view filter, the search field, a list row, the buttons, folders.
    PluginTab,
    PluginFilter,
    PluginSearch,
    PluginRow(usize),
    PluginFav,
    PluginEnable,
    PluginScan,
    PluginRescan,
    PluginCancel,
    PluginFolder(usize),
    PluginFolderField,
    PluginAddFolder,
    PluginBrowse,
    PluginRemoveFolder,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Item {
    /// Accent section heading.
    Heading(String),
    /// Dim row label.
    Label(String),
    Control(Ctl),
    /// Dim wrapped text (`size` px).
    Text(String, f32),
    /// The on-screen key map of the computer keyboard.
    KeyMap,
    /// Shortcut row name.
    ShortcutName(usize),
    /// Message line beside "Reset all" and the key list under the rows.
    Message,
    KeyList,
}

#[derive(Clone, Debug)]
pub struct Placed {
    pub item: Item,
    pub rect: Rect,
}

#[derive(Clone, Debug)]
pub struct PanelLayout {
    /// Everything right of the rail.
    pub panel: Rect,
    pub menu: Rect,
    /// Viewport of the current page.
    pub body: Rect,
    pub items: Vec<Placed>,
    /// Height of the whole form (scrolling pages); 0 for the Shortcuts page.
    pub content_h: f32,
}

impl PanelLayout {
    pub fn control_at(&self, x: f32, y: f32) -> Option<(Ctl, Rect)> {
        let p = yamaar_gfx::Point::new(x, y);
        if self.menu.contains(p) {
            return Some((Ctl::SectionMenu, self.menu));
        }
        if !self.body.contains(p) {
            return None;
        }
        self.items.iter().rev().find_map(|it| match it.item {
            Item::Control(c) if it.rect.contains(p) => Some((c, it.rect)),
            _ => None,
        })
    }

    pub fn control_rect(&self, c: Ctl) -> Option<Rect> {
        if c == Ctl::SectionMenu {
            return Some(self.menu);
        }
        self.items.iter().find_map(|it| match it.item {
            Item::Control(k) if k == c => Some(it.rect),
            _ => None,
        })
    }

    pub fn max_scroll(&self) -> f32 {
        (self.content_h - self.body.h).max(0.0)
    }
}

enum Form {
    Heading(&'static str),
    Row(&'static str, Item, f32),
    Full(Item, f32),
}

/// Room for a wrapped text of the device pages: a generous guess of 34 characters per line (the narrowest sidebar) so
/// nothing is cut off; the page scrolls when it is long.
pub(crate) fn text_height(t: &str) -> f32 {
    let lines: usize = t.split('\n').map(|l| l.chars().count() / 34 + 1).sum();
    lines as f32 * 15.0 + 4.0
}

const AUTO_SAVE_TEXT: &str = "Auto-save keeps recovery copies of unsaved changes in the settings folder, never in your project file, and offers them on the Projects page after a crash. A normal Save removes them. Backups (.bak) are a different thing: the previous file kept when you Save.";

fn form_for(st: &SettingsState) -> Vec<Form> {
    match st.section() {
        Section::Audio if st.audio.available => vec![
            Form::Heading("Audio device"),
            Form::Row("Driver", Item::Control(Ctl::AudioDriver), 26.0),
            Form::Row("Audio Output Device", Item::Control(Ctl::AudioOutput), 26.0),
            Form::Row("Audio Input Device", Item::Control(Ctl::AudioInput), 26.0),
            Form::Full(Item::Control(Ctl::AudioRefresh), 26.0),
            Form::Row("Sample rate", Item::Control(Ctl::AudioRate), 26.0),
            Form::Row("Buffer size", Item::Control(Ctl::AudioBuffer), 26.0),
            Form::Row("Rec. offset", Item::Control(Ctl::AudioOffset), 26.0),
            Form::Full(Item::Control(Ctl::TestTone), 26.0),
            Form::Full(
                Item::Text(st.audio.info.clone(), 11.5),
                text_height(&st.audio.info),
            ),
            Form::Full(
                Item::Text(st.audio.inputs_text(), 11.0),
                text_height(&st.audio.inputs_text()),
            ),
        ],
        Section::Audio => vec![
            Form::Heading("Audio device"),
            Form::Full(
                Item::Text("The audio engine is not available.".into(), 11.5),
                54.0,
            ),
        ],
        Section::Plugins => {
            let pv = &st.plugins;
            let mut v = vec![Form::Heading("Plugin management")];
            if !pv.available {
                v.push(Form::Full(
                    Item::Text(
                        "Plugin management is not available: this session has no settings folder."
                            .into(),
                        11.5,
                    ),
                    54.0,
                ));
                return v;
            }
            let head = format!("{}\n{}", pv.totals, pv.formats);
            v.push(Form::Full(
                Item::Text(head.clone(), 11.0),
                text_height(&head),
            ));
            v.push(Form::Row("Show", Item::Control(Ctl::PluginTab), 26.0));
            v.push(Form::Row("Filter", Item::Control(Ctl::PluginFilter), 26.0));
            v.push(Form::Row("Search", Item::Control(Ctl::PluginSearch), 26.0));
            v.push(Form::Heading("Plugins"));
            if pv.rows.is_empty() {
                v.push(Form::Full(Item::Text(pv.empty_text(), 11.5), 36.0));
            }
            for i in 0..pv.rows.len() {
                v.push(Form::Full(Item::Control(Ctl::PluginRow(i)), 22.0));
            }
            if pv.more > 0 {
                let t = format!("{} more match: narrow the search to see them.", pv.more);
                v.push(Form::Full(Item::Text(t, 11.0), 20.0));
            }
            v.push(Form::Full(Item::Control(Ctl::PluginFav), 24.0));
            v.push(Form::Full(Item::Control(Ctl::PluginEnable), 24.0));
            v.push(Form::Heading("Scan"));
            v.push(Form::Full(Item::Control(Ctl::PluginScan), 24.0));
            v.push(Form::Full(Item::Control(Ctl::PluginRescan), 24.0));
            if pv.scan.running {
                v.push(Form::Full(Item::Control(Ctl::PluginCancel), 24.0));
            }
            v.push(Form::Full(
                Item::Text(pv.scan_text(), 11.0),
                text_height(&pv.scan_text()),
            ));
            let pt = pv.problems_text();
            if !pt.is_empty() {
                v.push(Form::Full(Item::Text(pt.clone(), 11.0), text_height(&pt)));
            }
            v.push(Form::Heading("Plugin folders"));
            for i in 0..pv.folders.len() {
                v.push(Form::Full(Item::Control(Ctl::PluginFolder(i)), 20.0));
            }
            v.push(Form::Row(
                "Add folder",
                Item::Control(Ctl::PluginFolderField),
                26.0,
            ));
            v.push(Form::Full(Item::Control(Ctl::PluginAddFolder), 24.0));
            v.push(Form::Full(Item::Control(Ctl::PluginBrowse), 24.0));
            v.push(Form::Full(Item::Control(Ctl::PluginRemoveFolder), 24.0));
            if !pv.note.is_empty() {
                v.push(Form::Full(
                    Item::Text(pv.note.clone(), 11.0),
                    text_height(&pv.note),
                ));
            }
            v
        }
        Section::Midi if st.midi.available => {
            let mut v = vec![Form::Heading("MIDI inputs")];
            for i in 0..st.midi.inputs.len() {
                v.push(Form::Full(Item::Control(Ctl::MidiInput(i)), 22.0));
            }
            v.push(Form::Heading("MIDI options"));
            v.push(Form::Row(
                "Input channel",
                Item::Control(Ctl::MidiChannel),
                26.0,
            ));
            v.push(Form::Full(Item::Control(Ctl::MidiClock), 22.0));
            v.push(Form::Full(Item::Control(Ctl::MidiThru), 22.0));
            v.push(Form::Heading("MIDI outputs"));
            for o in &st.midi.outputs {
                v.push(Form::Full(Item::Text(o.clone(), 11.5), 18.0));
            }
            v.push(Form::Full(Item::Control(Ctl::MidiRefresh), 26.0));
            v.push(Form::Full(
                Item::Text(st.midi.info(), 11.0),
                text_height(&st.midi.info()),
            ));
            v
        }
        Section::Midi => vec![
            Form::Heading("MIDI inputs"),
            Form::Full(
                Item::Text(st.midi.info(), 11.0),
                text_height(&st.midi.info()),
            ),
        ],
        Section::General => vec![
            Form::Heading("Interface"),
            Form::Row("UI scale", Item::Control(Ctl::ScaleSlider), 26.0),
            Form::Full(Item::Control(Ctl::AutoScale), 22.0),
            Form::Full(Item::Text(st.scale_hint(), 11.5), 18.0),
            Form::Row("Theme", Item::Control(Ctl::ThemeMenu), 26.0),
            Form::Row("Language", Item::Control(Ctl::Language), 26.0),
            Form::Full(
                Item::Text(st.language_hint(), 11.5),
                text_height(&st.language_hint()),
            ),
            Form::Full(Item::Control(Ctl::Tooltips), 22.0),
            Form::Heading("Project"),
            Form::Full(Item::Control(Ctl::Backups), 22.0),
            Form::Full(Item::Control(Ctl::AutoSave), 22.0),
            Form::Row(
                "Auto-save every",
                Item::Control(Ctl::AutoSaveInterval),
                26.0,
            ),
            Form::Full(
                Item::Text(AUTO_SAVE_TEXT.into(), 11.5),
                text_height(AUTO_SAVE_TEXT),
            ),
        ],
        Section::ComputerMidi => vec![
            Form::Heading("Computer MIDI keyboard"),
            Form::Full(Item::Control(Ctl::KbEnable), 22.0),
            Form::Full(Item::Text(String::new(), 11.5), 34.0), // the status line, filled by the painter
            Form::Row("Layout", Item::Control(Ctl::KbLayoutMenu), 26.0),
            Form::Row("Octave", Item::Control(Ctl::KbOctave), 26.0),
            Form::Row("Velocity", Item::Control(Ctl::KbVelocity), 26.0),
            Form::Heading("Key mapping (lit while a key sounds)"),
            Form::Full(Item::KeyMap, 90.0),
        ],
        Section::Shortcuts => Vec::new(),
    }
}

pub fn compute(area: Rect, st: &SettingsState) -> PanelLayout {
    compute_panel(
        Rect::new(area.x + RAIL_W, area.y, area.w - RAIL_W, area.h),
        st,
    )
}

/// The settings panel laid out in `area` (its top `TITLE_H` is the title row). The Studio's side panel and the Dashboard's
/// embedded panel use this with their own rectangles, so the controls and their hit areas are the same in both.
pub fn compute_panel(area: Rect, st: &SettingsState) -> PanelLayout {
    let panel = area;
    let inner = Rect::new(
        panel.x + 8.0,
        area.y + TITLE_H + 8.0,
        panel.w - 16.0,
        (area.h - TITLE_H - 16.0).max(0.0),
    );
    let menu = Rect::new(inner.x, inner.y, inner.w, 28.0);
    let body = Rect::new(inner.x, inner.y + 34.0, inner.w, (inner.h - 34.0).max(0.0));
    let mut items = Vec::new();
    let mut content_h = 0.0;

    if st.section() == Section::Shortcuts {
        // absolute layout, reduced by 8
        let r = body.inflate(-8.0);
        let mut y = r.y;
        for i in 0..ALL_COMMANDS.len() {
            let line = Rect::new(r.x, y, r.w, 28.0);
            let reset = Rect::new(line.right() - 60.0, line.y, 60.0, 28.0);
            let after_reset = line.right() - 60.0 - 6.0;
            let key_w = 190.0f32.min((after_reset - line.x).max(0.0));
            let key = Rect::new(after_reset - key_w, line.y, key_w, 28.0);
            let name_w = (key.x - 8.0 - line.x).max(0.0);
            items.push(Placed {
                item: Item::ShortcutName(i),
                rect: Rect::new(line.x, line.y, name_w, 28.0),
            });
            items.push(Placed {
                item: Item::Control(Ctl::ShortcutKey(i)),
                rect: key,
            });
            items.push(Placed {
                item: Item::Control(Ctl::ShortcutReset(i)),
                rect: reset,
            });
            y += 28.0 + 3.0;
        }
        y += 4.0;
        let bar = Rect::new(r.x, y, r.w, 28.0);
        let all_w = 160.0f32.min(bar.w);
        items.push(Placed {
            item: Item::Control(Ctl::ResetAll),
            rect: Rect::new(bar.right() - all_w, bar.y, all_w, 28.0),
        });
        items.push(Placed {
            item: Item::Message,
            rect: Rect::new(bar.x, bar.y, (bar.w - all_w).max(0.0), 28.0),
        });
        y += 28.0 + 6.0;
        items.push(Placed {
            item: Item::KeyList,
            rect: Rect::new(r.x, y, r.w, (r.bottom() - y).max(0.0)),
        });
    } else {
        let fw = (body.w - SCROLLBAR_W).max(100.0);
        let stacked = fw < 300.0;
        let (fx, fw_in) = (body.x + 8.0, fw - 16.0);
        let mut y = 8.0;
        let top = body.y - st.scroll;
        for f in form_for(st) {
            match f {
                Form::Heading(t) => {
                    items.push(Placed {
                        item: Item::Heading(t.into()),
                        rect: Rect::new(fx, top + y + 6.0, fw_in, 22.0),
                    });
                    y += 22.0 + 10.0;
                }
                Form::Full(item, h) => {
                    items.push(Placed {
                        item,
                        rect: Rect::new(fx, top + y, fw_in, h),
                    });
                    y += h + 8.0;
                }
                Form::Row(label, item, h) => {
                    if stacked {
                        items.push(Placed {
                            item: Item::Label(label.into()),
                            rect: Rect::new(fx, top + y, fw_in, 16.0),
                        });
                        items.push(Placed {
                            item,
                            rect: Rect::new(fx, top + y + 16.0, fw_in, h),
                        });
                        y += h + 16.0 + 8.0;
                    } else {
                        let lw = (fw_in * 0.4).floor();
                        items.push(Placed {
                            item: Item::Label(label.into()),
                            rect: Rect::new(fx, top + y, lw, h),
                        });
                        items.push(Placed {
                            item,
                            rect: Rect::new(fx + lw, top + y, fw_in - lw, h),
                        });
                        y += h + 8.0;
                    }
                }
            }
        }
        content_h = y + 8.0;
    }
    PanelLayout {
        panel,
        menu,
        body,
        items,
        content_h,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::settings::state::Flavour;

    fn area() -> Rect {
        Rect::new(0.0, 52.0, 315.0, 824.0)
    }

    #[test]
    fn general_page_stacks_rows_like_the_form_panel() {
        let st = SettingsState::new(Flavour::Sidebar);
        let l = compute(area(), &st);
        assert_eq!(l.menu, Rect::new(52.0, 52.0 + 31.0 + 8.0, 255.0, 28.0));
        let slider = l.control_rect(Ctl::ScaleSlider).unwrap();
        let theme = l.control_rect(Ctl::ThemeMenu).unwrap();
        assert_eq!(slider.h, 26.0);
        assert!(theme.y > slider.y);
        // 8 px margins inside the 10 px scroll bar
        assert_eq!(slider.x, l.body.x + 8.0);
        assert_eq!(slider.w, l.body.w - SCROLLBAR_W - 16.0);
        // a tall page needs no scrolling at this height
        assert_eq!(l.max_scroll(), 0.0);
    }

    #[test]
    fn a_short_panel_scrolls_and_scrolling_moves_the_rows() {
        let mut st = SettingsState::new(Flavour::Sidebar);
        st.select_section(5);
        let short = Rect::new(0.0, 52.0, 315.0, 300.0);
        let l = compute(short, &st);
        assert!(l.max_scroll() > 0.0);
        st.scroll = 40.0;
        let l2 = compute(short, &st);
        let a = l.control_rect(Ctl::KbOctave).unwrap();
        let b = l2.control_rect(Ctl::KbOctave).unwrap();
        assert_eq!(a.y - b.y, 40.0);
    }

    #[test]
    fn shortcut_rows_use_the_original_widths_and_the_name_vanishes_when_narrow() {
        let mut st = SettingsState::new(Flavour::Sidebar);
        st.select_section(4);
        let narrow = compute(area(), &st);
        let key = narrow.control_rect(Ctl::ShortcutKey(0)).unwrap();
        let reset = narrow.control_rect(Ctl::ShortcutReset(0)).unwrap();
        assert_eq!(reset.w, 60.0);
        assert!(
            key.w < 190.0,
            "a 255 px panel cannot give the key button its 190 px"
        );
        let name = narrow
            .items
            .iter()
            .find(|p| p.item == Item::ShortcutName(0))
            .unwrap();
        assert_eq!(name.rect.w, 0.0);
        // a wide Dashboard-sized page does
        let wide = compute(Rect::new(0.0, 52.0, 760.0, 700.0), &st);
        assert_eq!(wide.control_rect(Ctl::ShortcutKey(0)).unwrap().w, 190.0);
        let name = wide
            .items
            .iter()
            .find(|p| p.item == Item::ShortcutName(0))
            .unwrap();
        assert!(name.rect.w > 100.0);
    }

    #[test]
    fn hit_testing_finds_the_menu_and_the_controls() {
        let st = SettingsState::new(Flavour::Sidebar);
        let l = compute(area(), &st);
        let m = l.menu;
        assert_eq!(
            l.control_at(m.x + 5.0, m.y + 5.0).map(|c| c.0),
            Some(Ctl::SectionMenu)
        );
        let s = l.control_rect(Ctl::AutoScale).unwrap();
        assert_eq!(
            l.control_at(s.x + 3.0, s.y + 3.0).map(|c| c.0),
            Some(Ctl::AutoScale)
        );
        assert_eq!(l.control_at(1.0, 1.0), None);
    }
}
