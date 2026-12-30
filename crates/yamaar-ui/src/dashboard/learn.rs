//! Tutorials & Updates: four short lessons that can be started from here, the keys in use now, tips and news.

use super::ctl::{Ctl, CtlLook};
use super::kit::{Kit, ACTION_GLYPHS, GAP, PAD, STRIP, T_BODY, T_CAPTION, T_SMALL, T_TITLE};
use super::surface::{body_top, cell, column};
use super::*;
use crate::lcd::Justify;
use yamaar_gfx::{Point, Rect};

/// The height of a lesson.
const LESSON_H: f32 = 268.0;

/// Name, steps, the action that starts it, and the quick action whose glyph and hue it has.
const LESSONS: [(&str, [&str; 3], DashAction, &str, usize); 4] = [
    (
        "Make a beat",
        [
            "Click steps in the rows to switch them on; drag across to paint. The bars below set each step's velocity.",
            "Drag the pattern from the Pattern list onto the arrangement, or press Place.",
            "Press Play (Space).",
        ],
        DashAction::CreateBeat,
        "Open the Beat Station",
        0,
    ),
    (
        "Record audio",
        [
            "The button below arms an audio track. The track menu's Record input picks the input.",
            "Press Record in the transport.",
            "Press Stop to keep the take.",
        ],
        DashAction::RecordAudio,
        "Arm a track",
        1,
    ),
    (
        "Write MIDI",
        [
            "The button below adds a MIDI track and opens the MIDI Editor.",
            "Draw notes with the pencil.",
            "Set a key in the MIDI Editor to snap to a scale.",
        ],
        DashAction::CreateMidi,
        "Open the MIDI Editor",
        2,
    ),
    (
        "Mix and export",
        [
            "Open the Mixer and set levels, pans and sends.",
            "Add effects in the Plugins tab of a track.",
            "Press Render, the download icon in the header, to export WAV, FLAC and more.",
        ],
        DashAction::StartMixing,
        "Open the Mixer",
        5,
    ),
];

const TIPS: [&str; 5] = [
    "Double-click a pattern clip to edit its pattern in the Beat Station.",
    "Route a Beat Station channel to a mixer track to give it inserts, sends and sidechain.",
    "Right-click a volume or pan control to create its automation lane.",
    "Freeze a heavy track (track menu) to save CPU; Unfreeze to edit it again.",
    "Ctrl / Cmd and + / - change the interface size; Ctrl / Cmd + 0 makes it automatic again.",
];

const NEWS: [&str; 5] = [
    "The Dashboard has the look of the workspace: the same colours, panels and buttons, in every theme.",
    "Templates show what they make, and a new project can start in a key and scale.",
    "The Dashboard uses the whole window, and lays itself out again in a small one.",
    "Audio inputs and outputs can be chosen by name, and come back when they are plugged in again.",
    "Plug-ins run in their own processes: one that crashes does not take the project with it.",
];

fn lesson(i: usize) -> Rect {
    let area = column();
    let n = if area.1 >= 1040.0 { 4 } else { 2 };
    cell(area, n, GAP, body_top(), LESSON_H, i)
}
fn start_button(i: usize) -> Rect {
    let r = lesson(i);
    Rect::new(r.x + PAD, r.bottom() - 46.0, r.w - 2.0 * PAD, 30.0)
}

/// The shortcut list as groups: a title and its (keys, what they do).
fn groups(text: &str) -> Vec<(String, Vec<(String, String)>)> {
    let mut v: Vec<(String, Vec<(String, String)>)> = Vec::new();
    for l in text.lines().filter(|l| !l.trim().is_empty()) {
        match l.split_once("  -  ") {
            Some((k, what)) if l.starts_with(' ') => {
                if let Some(g) = v.last_mut() {
                    g.1.push((k.trim().into(), what.trim().into()));
                }
            }
            _ => v.push((l.trim().trim_end_matches(':').into(), Vec::new())),
        }
    }
    v
}

const KEY_H: f32 = 24.0;

fn keys_rect(st: &DashboardState) -> Rect {
    let (x, w) = column();
    let y = lesson(LESSONS.len() - 1).bottom() + GAP;
    let h = columns(&groups(&st.shortcuts_text))
        .iter()
        .map(|c| c.iter().map(group_h).sum::<f32>())
        .fold(0.0f32, f32::max);
    Rect::new(x, y, w, STRIP + 14.0 + h.max(40.0))
}
fn group_h(g: &(String, Vec<(String, String)>)) -> f32 {
    40.0 + g.1.len() as f32 * KEY_H
}

type Group = (String, Vec<(String, String)>);

/// The groups in columns of about the same height, in their order.
fn columns(all: &[Group]) -> Vec<Vec<Group>> {
    let n = if column().1 >= 900.0 { 3 } else { 2 };
    let total: f32 = all.iter().map(group_h).sum();
    let mut out: Vec<Vec<Group>> = vec![Vec::new(); n];
    let (mut c, mut h) = (0, 0.0);
    for g in all {
        let gh = group_h(g);
        if c + 1 < n && h > 0.0 && h + gh * 0.5 > total / n as f32 {
            c += 1;
            h = 0.0;
        }
        h += gh;
        out[c].push(g.clone());
    }
    out
}

fn lower(st: &DashboardState, i: usize) -> Rect {
    // in a narrow column the lines need two rows each
    let h = if column().1 >= 1160.0 { 182.0 } else { 252.0 };
    cell(column(), 2, GAP, keys_rect(st).bottom() + GAP, h, i)
}
fn updates(st: &DashboardState) -> Rect {
    let (x, w) = column();
    Rect::new(x, lower(st, 0).bottom() + GAP, w, 84.0)
}

pub(crate) fn controls() -> Vec<Ctl> {
    LESSONS
        .iter()
        .enumerate()
        .map(|(i, l)| Ctl::new(l.3, l.2.clone(), start_button(i), CtlLook::Primary))
        .collect()
}

pub(crate) fn bottom(st: &DashboardState) -> f32 {
    updates(st).bottom()
}

pub(crate) fn draw(k: &mut Kit, st: &DashboardState) {
    for (i, (name, steps, _, _, action)) in LESSONS.iter().enumerate() {
        let r = lesson(i);
        let hue = k.action_hue(*action);
        k.strip_card(r, hue, false);
        let plate = Rect::new(r.x + PAD, r.y + 16.0, 30.0, 30.0);
        k.plate(plate, ACTION_GLYPHS[*action], hue);
        let x = plate.right() + 12.0;
        let head = Rect::new(x, plate.y, r.right() - x - 8.0, plate.h);
        k.text(true, name, head, T_TITLE, Justify::Left, k.p.text);
        let mut y = r.y + 60.0;
        for (n, step) in steps.iter().enumerate() {
            y = numbered(k, r, y, n + 1, step) + 8.0;
        }
    }
    keys(k, st);
    let lists: [(&str, &[&str]); 2] = [("Quick Tips", &TIPS), ("What's New", &NEWS)];
    for (i, (title, lines)) in lists.into_iter().enumerate() {
        let r = lower(st, i);
        k.card(r);
        k.title(r, title);
        let mut y = r.y + STRIP + 12.0;
        for l in lines {
            k.c.fill_circle(Point::new(r.x + PAD + 3.0, y + 9.0), 2.5, k.p.accent);
            let text = Rect::new(r.x + PAD + 16.0, y, r.w - 2.0 * PAD - 16.0, 40.0);
            y = k.para(l, text, T_BODY, 2, k.p.text) + 6.0;
        }
    }
    let r = updates(st);
    k.card(r);
    k.title(r, "Software Updates");
    let t = format!(
        "This is YamAarStudio {}. This build has no update service: it does not check for or download updates. Newer versions come from the developer.",
        env!("CARGO_PKG_VERSION")
    );
    let text = Rect::new(r.x + PAD, r.y + STRIP + 9.0, r.w - 2.0 * PAD, 40.0);
    k.para(&t, text, T_BODY, 2, k.p.text_dim);
}

fn numbered(k: &mut Kit, r: Rect, y: f32, n: usize, text: &str) -> f32 {
    let num = Rect::new(r.x + PAD, y, 18.0, 18.0);
    k.well(num);
    let label = n.to_string();
    k.text(true, &label, num, T_CAPTION, Justify::Centre, k.p.accent);
    let x = num.right() + 10.0;
    let area = Rect::new(x, y + 1.0, r.right() - x - 12.0, 60.0);
    k.para(text, area, T_SMALL, 4, k.p.text)
}

fn keys(k: &mut Kit, st: &DashboardState) {
    let r = keys_rect(st);
    k.card(r);
    k.title(r, "Keyboard Shortcuts");
    let cols = columns(&groups(&st.shortcuts_text));
    let n = cols.len();
    for (i, col) in cols.iter().enumerate() {
        let c = cell(
            (r.x + PAD, r.w - 2.0 * PAD),
            n,
            26.0,
            r.y + STRIP + 2.0,
            10.0,
            i,
        );
        let mut y = c.y;
        for (name, list) in col {
            k.left(true, name, c.x, y + 8.0, c.w, T_SMALL, k.p.accent);
            y += 32.0;
            for (key, what) in list {
                let kw = k.width(true, key, T_CAPTION) + 14.0;
                let cap = Rect::new(c.x, y, kw.min(c.w * 0.6), 20.0);
                k.well(cap);
                k.text(true, key, cap, T_CAPTION, Justify::Centre, k.p.text);
                let x = cap.right() + 10.0;
                let t = Rect::new(x, y, c.x + c.w - x, 20.0);
                k.text(false, what, t, T_SMALL, Justify::Left, k.p.text_dim);
                y += KEY_H;
            }
            y += 8.0;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_shortcut_text_becomes_groups_of_keys() {
        let g = groups("Always available (Settings changes these):\n  Space  -  Play\n  Ctrl+Z  -  Undo\n\nIn the timeline:\n  S  -  Split");
        assert_eq!(g.len(), 2);
        assert_eq!(g[0].1.len(), 2);
        assert_eq!(g[0].1[0], ("Space".to_string(), "Play".to_string()));
        assert_eq!(g[1].0, "In the timeline");
    }

    #[test]
    fn every_shortcut_group_is_in_a_column() {
        let text = crate::appmenu::shortcuts_text(&crate::settings::ShortcutMap::default());
        let all = groups(&text);
        assert!(all.iter().map(|g| g.1.len()).sum::<usize>() > 10);
        let placed: usize = columns(&all).iter().map(Vec::len).sum();
        assert_eq!(placed, all.len());
    }
}
