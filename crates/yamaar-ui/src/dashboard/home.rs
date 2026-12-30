//! Home: a console with the open project on the displays of the workspace's header, the quick actions, the projects as
//! strips that show their own tracks and clips, and beside them the pinned projects, the activity and the last export. A
//! card that is switched off leaves no hole: the others take its place.

use super::ctl::{Ctl, CtlLook};
use super::kit::{Kit, ACTION_GLYPHS, PAD, STRIP, T_BODY, T_DISPLAY, T_SMALL, T_TITLE};
use super::surface::{cell, column, content, size, BAR_H};
use super::*;
use crate::lcd::Justify;
use crate::palette::space;
use yamaar_gfx::{Point, Rect};

/// The gap between the cards, comfortable and compact.
pub const HOME_GAP: f32 = space::M;
pub const HOME_GAP_COMPACT: f32 = space::S;

pub fn home_gap(st: &DashboardState) -> f32 {
    if st.compact {
        HOME_GAP_COMPACT
    } else {
        HOME_GAP
    }
}

/// From a panel's top to what is in it.
const HEAD_H: f32 = STRIP + space::M;
/// The list without a project: the first steps, or one line about the search.
const FIRST_H: f32 = 236.0;
const NO_MATCH_H: f32 = 118.0;
const EXPORT_H: f32 = 128.0;

/// Height of a project's cover and of its whole card.
fn cover_h(st: &DashboardState) -> f32 {
    if st.compact {
        72.0
    } else {
        100.0
    }
}
fn project_h(st: &DashboardState) -> f32 {
    cover_h(st) + 48.0
}
fn pinned_pitch(st: &DashboardState) -> f32 {
    if st.compact {
        40.0
    } else {
        46.0
    }
}

/// Where everything on Home is.
struct Plan {
    hero: Rect,
    quick: Vec<(usize, Rect)>,
    search: Rect,
    recent: Option<Rect>,
    cols: usize,
    rows: usize,
    pinned: Option<Rect>,
    activity: Option<Rect>,
    export: Option<Rect>,
    startup: Rect,
}

/// The project list is shown when its card is on, and also while Open Project or a search asks for it.
fn list_shown(st: &DashboardState) -> bool {
    st.cards[CARD_RECENT] || st.show_all || !st.search.trim().is_empty()
}

fn plan(st: &DashboardState) -> Plan {
    let (x, w) = column();
    let gap = home_gap(st);
    let tall = size().1;
    let c = content();
    let hero_h = match (st.cards[CARD_WELCOME], st.compact || tall < 760.0) {
        (false, _) => BAR_H,
        (true, true) => 108.0,
        (true, false) => 124.0,
    };
    let hero = Rect::new(c.x, 0.0, c.w, hero_h);
    let mut y = hero.bottom() + gap;

    let mut quick = Vec::new();
    if st.cards[CARD_QUICK] && !st.quick.is_empty() {
        let shown: Vec<usize> = st
            .quick
            .iter()
            .filter_map(|id| QUICK_IDS.iter().position(|q| q == id))
            .collect();
        let fits = ((w + gap) / (158.0 + gap)).floor().max(1.0) as usize;
        let n = if shown.len() <= fits {
            shown.len()
        } else {
            shown.len().div_ceil(2).min(fits)
        };
        let h = if st.compact { 40.0 } else { 48.0 };
        for (i, q) in shown.iter().enumerate() {
            quick.push((*q, cell((x, w), n, gap, y, h, i)));
        }
        y = quick.last().map_or(y, |q| q.1.bottom()) + gap;
    }

    let side = [
        st.cards[CARD_PINNED].then(|| pinned_h(st)),
        st.cards[CARD_ACTIVITY].then(|| activity_h(st)),
        st.cards[CARD_EXPORT].then_some(EXPORT_H),
    ];
    let any_side = side.iter().any(Option::is_some);
    let two = w >= 860.0 && any_side && list_shown(st);
    let left_w = if two { (w * 0.655 - gap).floor() } else { w };

    let n = recent_list_len(st);
    let cols =
        (((left_w - 2.0 * PAD + ITEM_GAP) / (188.0 + ITEM_GAP)).floor() as usize).clamp(2, 7);
    let row_h = project_h(st) + ITEM_GAP;
    // as many rows as the window has room for, two at least; the list scrolls to the rest
    let room = ((tall - y - HEAD_H - 70.0) / row_h).floor().max(2.0) as usize;
    let rows = n.div_ceil(cols).clamp(1, room.min(4));
    let mut left_y = y;
    let recent = list_shown(st).then(|| {
        let h = if n > 0 {
            HEAD_H + rows as f32 * row_h + 2.0
        } else if first_start(st) {
            FIRST_H
        } else {
            NO_MATCH_H
        };
        let r = Rect::new(x, y, left_w, h);
        left_y = r.bottom() + gap;
        r
    });
    let search = recent.map_or(Rect::new(0.0, 0.0, 0.0, 0.0), |r| {
        Rect::new(r.right() - 254.0, r.y + 3.0, 250.0, 25.0)
    });

    let mut spots = [None; 3];
    let mut right_y = y;
    if two {
        let rx = x + left_w + gap;
        for (spot, h) in spots.iter_mut().zip(side) {
            if let Some(h) = h {
                *spot = Some(Rect::new(rx, right_y, x + w - rx, h));
                right_y += h + gap;
            }
        }
    } else {
        // under the list, side by side when there is room
        let count = side.iter().flatten().count();
        let across = if w >= 700.0 { count.max(1) } else { 1 };
        let cw = (w - gap * (across as f32 - 1.0)) / across as f32;
        let tallest = side.iter().flatten().copied().fold(0.0f32, f32::max);
        let mut i = 0;
        right_y = left_y;
        for (spot, h) in spots.iter_mut().zip(side) {
            if let Some(h) = h {
                let h = if across > 1 { tallest } else { h };
                let cx = x + (i % across) as f32 * (cw + gap);
                *spot = Some(Rect::new(cx, right_y, cw, h));
                i += 1;
                if i % across == 0 {
                    right_y += h + gap;
                }
            }
        }
    }
    // the last card of the shorter side grows, so that both columns end together
    let recent = recent.map(|r| {
        if two && n > 0 && right_y > left_y {
            Rect::new(r.x, r.y, r.w, r.h + right_y - left_y)
        } else {
            r
        }
    });
    if two && left_y > right_y {
        if let Some(r) = spots.iter_mut().flatten().last() {
            r.h += left_y - right_y;
        }
    }
    let startup = Rect::new(x, left_y.max(right_y), w, 40.0);
    Plan {
        hero,
        quick,
        search,
        recent,
        cols,
        rows,
        pinned: spots[0],
        activity: spots[1],
        export: spots[2],
        startup,
    }
}

fn pinned_h(st: &DashboardState) -> f32 {
    if st.pinned.is_empty() {
        88.0
    } else {
        HEAD_H + st.pinned.len() as f32 * pinned_pitch(st)
    }
}
fn activity_pitch(st: &DashboardState) -> f32 {
    if st.compact {
        22.0
    } else {
        26.0
    }
}
fn activity_h(st: &DashboardState) -> f32 {
    let n = st.activity.len().clamp(2, ACTIVITY_SHOWN);
    HEAD_H + n as f32 * activity_pitch(st) + 6.0
}

/// Between the projects of the list.
const ITEM_GAP: f32 = space::M;

const NOWHERE: Rect = Rect::new(0.0, 0.0, 0.0, 0.0);

pub fn search_field(st: &DashboardState) -> Rect {
    plan(st).search
}
pub fn recent_card(st: &DashboardState) -> Rect {
    plan(st).recent.unwrap_or(NOWHERE)
}
pub fn pinned_card(st: &DashboardState) -> Rect {
    plan(st).pinned.unwrap_or(NOWHERE)
}
pub fn activity_card(st: &DashboardState) -> Rect {
    plan(st).activity.unwrap_or(NOWHERE)
}
pub fn export_card(st: &DashboardState) -> Rect {
    plan(st).export.unwrap_or(NOWHERE)
}
pub fn startup_row(st: &DashboardState) -> Rect {
    plan(st).startup
}
pub fn startup_switch(st: &DashboardState) -> Rect {
    startup_switch_in(startup_row(st))
}
fn startup_switch_in(r: Rect) -> Rect {
    Rect::new(r.x + PAD - 2.0, r.y + 6.0, 210.0, 28.0)
}
/// "Show in folder" on the Last Export card.
pub fn export_button(st: &DashboardState) -> Rect {
    export_button_in(export_card(st))
}
fn export_button_in(r: Rect) -> Rect {
    Rect::new(r.x + PAD, r.y + 88.0, 130.0, 28.0)
}

/// The projects the card shows at once; the rest is reached by scrolling.
pub fn recent_rows(st: &DashboardState) -> usize {
    let p = plan(st);
    recent_list_len(st).min(p.cols * p.rows)
}

/// The first project the card shows: whole rows of covers scroll, and the last row can always be reached.
pub fn recent_first_row(st: &DashboardState) -> usize {
    let p = plan(st);
    let last = recent_list_len(st).div_ceil(p.cols).saturating_sub(p.rows);
    st.recent_scroll.div_ceil(p.cols).min(last) * p.cols
}

/// The card of the `i`-th project shown.
pub fn recent_row_rect(st: &DashboardState, i: usize) -> Rect {
    project_rect(st, &plan(st), i)
}
fn project_rect(st: &DashboardState, p: &Plan, i: usize) -> Rect {
    let r = p.recent.unwrap_or(NOWHERE);
    cell(
        (r.x + PAD, r.w - 2.0 * PAD),
        p.cols,
        ITEM_GAP,
        r.y + HEAD_H,
        project_h(st),
        i,
    )
}

/// The pin at the top right of a project's cover.
pub fn pin_button_rect(st: &DashboardState, i: usize) -> Rect {
    pin_in(recent_row_rect(st, i))
}
fn pin_in(r: Rect) -> Rect {
    Rect::new(r.right() - 36.0, r.y + 11.0, 26.0, 24.0)
}

pub fn pinned_row_rect(st: &DashboardState, i: usize) -> Rect {
    pinned_in(st, pinned_card(st), i)
}
fn pinned_in(st: &DashboardState, r: Rect, i: usize) -> Rect {
    let p = pinned_pitch(st);
    Rect::new(
        r.x + space::S,
        r.y + STRIP + 6.0 + i as f32 * p,
        r.w - 2.0 * space::S,
        p - 2.0,
    )
}

/// The buttons of the console.
const BUTTON_H: f32 = 32.0;

/// The buttons of the header and the quick actions: label, action, place, enabled.
pub fn home_buttons(st: &DashboardState) -> Vec<(&'static str, DashAction, Rect, bool)> {
    buttons(st, &plan(st))
}

fn buttons(st: &DashboardState, p: &Plan) -> Vec<(&'static str, DashAction, Rect, bool)> {
    let mut v = Vec::new();
    let y = p.hero.bottom() - BUTTON_H - 1.0 - if st.cards[CARD_WELCOME] { 12.0 } else { 10.0 };
    let mut x = column().0;
    let open = if st.show_all {
        "Recent Projects"
    } else {
        "Open Project"
    };
    let list = [
        ("New Project", DashAction::NewProject, 116.0, true),
        (open, DashAction::ToggleAllProjects, 124.0, true),
        (
            "Browse for a file...",
            DashAction::BrowseProject,
            150.0,
            st.show_all,
        ),
        (
            "Continue Last Project",
            DashAction::Continue,
            170.0,
            st.cards[CARD_CONTINUE],
        ),
    ];
    for (label, a, w, shown) in list {
        if shown {
            v.push((label, a, Rect::new(x, y, w, BUTTON_H), true));
            x += w + space::S;
        }
    }
    for (index, r) in &p.quick {
        let (label, a) = &QUICK_LABELS[*index];
        v.push((label, a.clone(), *r, true));
    }
    v
}

/// The steps a first start offers in place of an empty list.
const FIRST_STEPS: [(&str, &str, DashAction, usize); 3] = [
    (
        "Pick a template",
        "Tracks, a beat and effects are set up for you.",
        DashAction::GoToPage(1),
        1,
    ),
    (
        "Make a beat",
        "Click steps in the Beat Station and press Play.",
        DashAction::CreateBeat,
        2,
    ),
    (
        "Learn the basics",
        "Beats, recording, MIDI and export in a few steps.",
        DashAction::GoToPage(6),
        6,
    ),
];

fn step_rect(r: Rect, i: usize) -> Rect {
    cell(
        (r.x + PAD, r.w - 2.0 * PAD),
        3,
        ITEM_GAP,
        r.y + 102.0,
        118.0,
        i,
    )
}

/// True when there is no project at all yet (not even one the search hides).
fn first_start(st: &DashboardState) -> bool {
    project_list(st).is_empty() && st.search.trim().is_empty()
}

pub(crate) fn home_controls(st: &DashboardState) -> Vec<Ctl> {
    let p = plan(st);
    let mut v: Vec<Ctl> = buttons(st, &p)
        .into_iter()
        .map(|(label, a, r, enabled)| {
            let look = match a {
                DashAction::NewProject => CtlLook::Primary,
                DashAction::ToggleAllProjects
                | DashAction::BrowseProject
                | DashAction::Continue => CtlLook::Button,
                _ => CtlLook::Own,
            };
            Ctl::new(label, a, r, look).enabled(enabled)
        })
        .collect();
    if let Some(r) = p.recent {
        v.push(
            Ctl::new(
                st.search.clone(),
                DashAction::FocusSearch,
                p.search,
                CtlLook::Field("Search projects...", Some(Glyph::Search)),
            )
            .on(st.search_focus),
        );
        let first = recent_first_row(st);
        let names = recent_matches(st);
        let shown = names.len().min(recent_list_len(st)).saturating_sub(first);
        for i in 0..shown.min(p.cols * p.rows) {
            let card = project_rect(st, &p, i);
            let (name, key) = names[first + i];
            let pinned = st.pinned.iter().any(|(_, k)| k == key);
            v.push(
                Ctl::new(
                    "Pin",
                    DashAction::TogglePin(first + i),
                    pin_in(card),
                    CtlLook::Own,
                )
                .on(pinned),
            );
            v.push(Ctl::new(
                name.clone(),
                DashAction::Recent(first + i),
                card,
                CtlLook::Own,
            ));
        }
        if first_start(st) {
            for (i, (label, _, a, _)) in FIRST_STEPS.iter().enumerate() {
                v.push(Ctl::new(*label, a.clone(), step_rect(r, i), CtlLook::Own));
            }
        }
    }
    if let Some(r) = p.pinned {
        for (i, (name, _)) in st.pinned.iter().enumerate() {
            let row = pinned_in(st, r, i);
            v.push(
                Ctl::new(
                    "Unpin",
                    DashAction::Unpin(i),
                    Rect::new(row.right() - 34.0, row.y, 34.0, row.h),
                    CtlLook::Own,
                )
                .on(true),
            );
            v.push(Ctl::new(
                name.clone(),
                DashAction::OpenPinned(i),
                row,
                CtlLook::Own,
            ));
        }
    }
    if let Some(r) = p.export {
        v.push(
            Ctl::new(
                "Show in folder",
                DashAction::ShowExport,
                export_button_in(r),
                CtlLook::Button,
            )
            .enabled(export_can_reveal(st)),
        );
    }
    v.push(
        Ctl::new(
            "Show Dashboard on Startup",
            DashAction::ToggleStartup,
            startup_switch_in(p.startup),
            CtlLook::Toggle,
        )
        .on(st.show_on_startup),
    );
    v
}

pub(crate) fn home_bottom(st: &DashboardState) -> f32 {
    startup_row(st).bottom()
}

pub(crate) fn draw_home(k: &mut Kit, st: &DashboardState) {
    let p = plan(st);
    hero(k, st, p.hero);
    for (index, r) in &p.quick {
        quick(k, *index, *r);
    }
    if let Some(r) = p.recent {
        recent(k, st, &p, r);
    }
    if let Some(r) = p.pinned {
        pinned(k, st, r);
    }
    if let Some(r) = p.activity {
        activity(k, st, r);
    }
    if let Some(r) = p.export {
        export(k, st, r);
    }
    startup(k, st, p.startup);
}

/// The console: what is open, on the displays of the workspace's header, and what to do next.
fn hero(k: &mut Kit, st: &DashboardState, r: Rect) {
    k.bar(r);
    let (x, w) = column();
    let sum = st.open_summary.as_ref();
    let mut right = x + w;
    if st.cards[CARD_WELCOME] {
        // the arrangement of the open project, where there is room for it
        if w >= 1040.0 {
            let map = Rect::new(right - 236.0, r.y + 12.0, 236.0, r.h - 25.0);
            k.cover(map, sum);
            right = map.x - space::S;
        }
        let y = r.y + 12.0;
        let text_w = right - 2.0 * (LCD_W + space::S) - x;
        k.left(
            true,
            "Welcome to YamAarStudio",
            x,
            y - 2.0,
            text_w,
            T_DISPLAY,
            k.p.text,
        );
        let line = if st.unsaved {
            format!("Open project: {} (unsaved changes)", st.project_name)
        } else {
            format!("Open project: {}", st.project_name)
        };
        k.left(false, &line, x, y + 28.0, text_w, T_BODY, k.p.text_dim);
    }
    let dash = || "-".to_string();
    let shown = [
        ("BPM", sum.map_or_else(dash, |s| format!("{:.2}", s.bpm))),
        (
            "SIGNATURE",
            sum.map_or_else(dash, |s| format!("{}/{}", s.sig.0, s.sig.1)),
        ),
        ("TRACKS", sum.map_or_else(dash, |s| s.tracks.to_string())),
        ("CLIPS", sum.map_or_else(dash, |s| s.clips.to_string())),
    ];
    if st.cards[CARD_WELCOME] {
        let h = ((r.h - 25.0 - space::S) * 0.5).min(40.0);
        let top = r.y + 12.0 + (r.h - 25.0 - 2.0 * h - space::S) * 0.5;
        let x0 = right - 2.0 * LCD_W - space::S;
        for (i, (name, v)) in shown.iter().enumerate() {
            let b = Rect::new(
                x0 + (i % 2) as f32 * (LCD_W + space::S),
                top + (i / 2) as f32 * (h + space::S),
                LCD_W,
                h,
            );
            k.lcd(b, name, v);
        }
    } else if w >= 860.0 {
        for (i, (name, v)) in shown.iter().enumerate() {
            let bx = right - (4 - i) as f32 * (LCD_W + space::XS) + space::XS;
            k.lcd(Rect::new(bx, r.y + 7.0, LCD_W, 36.0), name, v);
        }
    }
}
/// The width of the header's BPM display.
const LCD_W: f32 = 76.0;

/// A quick action: a wide button of the toolbar.
fn quick(k: &mut Kit, index: usize, r: Rect) {
    k.surface(r);
    let side = 20.0;
    let g = Rect::new(r.x + 14.0, r.y + (r.h - side) * 0.5, side, side);
    let hue = k.action_hue(index);
    k.glyph(ACTION_GLYPHS[index], g, hue);
    let x = g.right() + space::M;
    k.text(
        true,
        QUICK_LABELS[index].0,
        Rect::new(x, r.y, r.right() - x - 6.0, r.h),
        T_BODY,
        Justify::Left,
        k.p.text,
    );
}

fn recent(k: &mut Kit, st: &DashboardState, p: &Plan, r: Rect) {
    k.card(r);
    let n = recent_matches(st).len();
    let title = if !st.search.trim().is_empty() {
        format!("Search results ({n})")
    } else if st.show_all {
        format!("All projects ({})", st.all_projects.len())
    } else {
        "Recent Projects".to_string()
    };
    k.title(r, &title);
    if n == 0 {
        empty(k, st, r);
        return;
    }
    let first = recent_first_row(st);
    let names = recent_matches(st);
    let len = recent_list_len(st);
    let now = now_secs();
    for i in 0..len.saturating_sub(first).min(p.cols * p.rows) {
        let (name, key) = names[first + i];
        project(k, st, project_rect(st, p, i), name, key, now);
    }
    let shown_h = p.rows as f32 * (project_h(st) + ITEM_GAP) - ITEM_GAP;
    k.scrollbar(
        Rect::new(r.right() - 11.0, r.y + HEAD_H, 8.0, shown_h),
        (first / p.cols) as f32,
        p.rows as f32,
        len.div_ceil(p.cols) as f32,
    );
}

/// A project as a strip: its colour on top, its arrangement, its name and when it was saved.
fn project(k: &mut Kit, st: &DashboardState, r: Rect, name: &str, key: &str, now: u64) {
    let hot = k.over(r);
    let open = st.open_key.as_deref() == Some(key);
    k.strip_card(r, kit::project_colour(name), open);
    let cover = Rect::new(r.x + 8.0, r.y + 10.0, r.w - 16.0, cover_h(st) - 10.0);
    k.cover(cover, st.summaries.get(key));
    if open {
        k.tag(cover.x + 5.0, cover.y + 5.0, "Open now", k.p.accent);
    }
    let pinned = st.pinned.iter().any(|(_, x)| x == key);
    let pin = pin_in(r);
    if hot || pinned {
        k.well(pin);
        k.star(pin.x + pin.w * 0.5, pin.y + pin.h * 0.5, pinned);
    }
    let (x, w) = (r.x + 10.0, r.w - 20.0);
    k.left(true, name, x, cover.bottom() + 6.0, w, T_BODY, k.p.text);
    let when = st
        .modified
        .get(key)
        .map_or_else(String::new, |t| time_ago(*t, now));
    let line = match st.summaries.get(key) {
        Some(s) if when.is_empty() => format!("{} BPM", s.bpm_text()),
        Some(s) => format!("{when}  ·  {} BPM", s.bpm_text()),
        None => when,
    };
    k.left(
        false,
        &line,
        x,
        cover.bottom() + 25.0,
        w,
        T_SMALL,
        k.p.text_dim,
    );
}

fn empty(k: &mut Kit, st: &DashboardState, r: Rect) {
    let (x, w) = (r.x + PAD, r.w - 2.0 * PAD);
    let y = r.y + HEAD_H;
    if !first_start(st) {
        let t = format!("No project matches \"{}\".", st.search.trim());
        k.left(true, &t, x, y + 4.0, w, T_TITLE, k.p.text);
        let hint = "Clear the search, or use Open Project to look through every project.";
        k.left(false, hint, x, y + 28.0, w, T_BODY, k.p.text_dim);
        return;
    }
    k.left(
        true,
        "Your first song starts here",
        x,
        y,
        w,
        T_TITLE,
        k.p.text,
    );
    let t = "No saved projects yet. Create one with New Project or a template.";
    k.left(false, t, x, y + 24.0, w, T_BODY, k.p.text_dim);
    for (i, (name, what, _, page)) in FIRST_STEPS.iter().enumerate() {
        let b = step_rect(r, i);
        let hue = k.p.accent_text();
        k.strip_card(b, hue, false);
        k.plate(
            Rect::new(b.x + 12.0, b.y + 14.0, 30.0, 30.0),
            NAV_ITEMS[*page].1,
            hue,
        );
        let head = Rect::new(b.x + 52.0, b.y + 14.0, b.w - 62.0, 30.0);
        k.text(true, name, head, T_BODY, Justify::Left, k.p.text);
        let text = Rect::new(b.x + 12.0, b.y + 54.0, b.w - 24.0, 50.0);
        k.para(what, text, T_SMALL, 3, k.p.text_dim);
    }
}

fn pinned(k: &mut Kit, st: &DashboardState, r: Rect) {
    k.card(r);
    k.title(r, "Pinned Projects");
    if st.pinned.is_empty() {
        let t = "Pin a project with the star on its cover to keep it here.";
        let area = Rect::new(r.x + PAD, r.y + HEAD_H - 2.0, r.w - 2.0 * PAD, 40.0);
        k.para(t, area, T_BODY, 2, k.p.text_dim);
        return;
    }
    let now = now_secs();
    for (i, (name, key)) in st.pinned.iter().enumerate() {
        let b = pinned_in(st, r, i);
        k.row_wash(b, false);
        // the head of a track: its colour, then what is in it
        let band = Rect::new(b.x + 6.0, b.y + 5.0, 3.0, b.h - 10.0);
        k.c.fill_rounded_rect(band, 1.5, kit::project_colour(name));
        k.cover(
            Rect::new(b.x + 13.0, b.y + 5.0, 48.0, b.h - 10.0),
            st.summaries.get(key),
        );
        let (x, w) = (b.x + 71.0, b.w - 107.0);
        let mid = b.y + b.h * 0.5;
        k.left(true, name, x, mid - 18.0, w, T_BODY, k.p.text);
        let when = match st.modified.get(key) {
            Some(t) => time_ago(*t, now),
            None => "The file is not there now".into(),
        };
        k.left(false, &when, x, mid, w, T_SMALL, k.p.text_dim);
        k.star(b.right() - 17.0, mid, true);
    }
}

/// The colour of a line of the log, by its verb: done, plain, or gone wrong.
fn verb_hue(k: &Kit, text: &str) -> Color {
    match text.split(' ').next().unwrap_or("") {
        "Saved" | "Exported" => k.p.ok,
        "Opened" | "Started" => k.p.accent,
        _ => k.p.danger,
    }
}

fn activity(k: &mut Kit, st: &DashboardState, r: Rect) {
    k.card(r);
    k.title(r, "Recent Activity");
    let y0 = r.y + STRIP + 6.0;
    if st.activity.is_empty() {
        let t = "Nothing yet. Opening, saving and exporting projects shows up here.";
        let area = Rect::new(r.x + PAD, y0 + 4.0, r.w - 2.0 * PAD, 40.0);
        k.para(t, area, T_BODY, 2, k.p.text_dim);
        return;
    }
    let now = now_secs();
    let pitch = activity_pitch(st);
    for (i, (when, text)) in st.activity.iter().take(ACTIVITY_SHOWN).enumerate() {
        let y = y0 + i as f32 * pitch;
        let hue = verb_hue(k, text);
        k.c.fill_circle(Point::new(r.x + PAD + 3.0, y + pitch * 0.5), 3.0, hue);
        let ago = time_ago(*when, now);
        let aw = k.width(false, &ago, T_SMALL);
        let x = r.x + PAD + 16.0;
        let a = Rect::new(r.right() - PAD - aw, y, aw, pitch);
        let t = Rect::new(x, y, a.x - x - space::S, pitch);
        k.text(false, text, t, T_BODY, Justify::Left, k.p.text);
        k.text(false, &ago, a, T_SMALL, Justify::Right, k.p.text_dim);
    }
}

fn export(k: &mut Kit, st: &DashboardState, r: Rect) {
    k.card(r);
    k.title(r, "Last Export");
    let (x, w) = (r.x + PAD, r.w - 2.0 * PAD);
    let (a, b) = match &st.last_export {
        None => (
            "No export yet".to_string(),
            "Render your song with the Render button in the workspace.".to_string(),
        ),
        Some(e) if e.ok => {
            let name = std::path::Path::new(&e.file)
                .file_name()
                .map_or_else(|| e.file.clone(), |n| n.to_string_lossy().to_string());
            let gone = if std::path::Path::new(&e.file).exists() {
                ""
            } else {
                "  ·  the file is no longer there"
            };
            let ago = time_ago(e.when, now_secs());
            (
                name,
                format!("{}  ·  {:.1} s  ·  {ago}{gone}", e.format, e.seconds),
            )
        }
        Some(e) => (
            format!("The last export did not finish: {}", e.error),
            time_ago(e.when, now_secs()),
        ),
    };
    k.left(true, &a, x, r.y + 40.0, w, T_BODY, k.p.text);
    k.left(false, &b, x, r.y + 60.0, w, T_SMALL, k.p.text_dim);
}

fn startup(k: &mut Kit, st: &DashboardState, r: Rect) {
    k.card(r);
    let t = if st.show_on_startup {
        "ON: YamAarStudio starts here, on the Dashboard."
    } else {
        "OFF: YamAarStudio opens your last project's workspace directly (the Dashboard when there is no valid recent project)."
    };
    let x = startup_switch_in(r).right() + space::M;
    let at = Rect::new(x, r.y, r.right() - x - PAD, r.h);
    k.text(false, t, at, T_SMALL, Justify::Left, k.p.text_dim);
}
