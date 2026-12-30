//! Dashboard Settings: what Home shows, what the program starts with, and where projects are looked for.

use super::ctl::{Ctl, CtlLook};
use super::kit::{Kit, GAP, PAD, STRIP, T_BODY, T_SMALL, T_TITLE};
use super::surface::{body_top, cell, column};
use super::*;
use crate::lcd::Justify;
use yamaar_gfx::Rect;

const ROW: f32 = 30.0;
/// From a panel's top to its first row.
const HEAD: f32 = STRIP + 8.0;
/// Pinned projects listed here; the Home page lists them all.
const PINS: usize = 6;

struct Plan {
    startup: Rect,
    recent: Rect,
    cards: Rect,
    quick: Rect,
    favourites: Rect,
    pinned: Rect,
    library: Rect,
}

fn plan(st: &DashboardState) -> Plan {
    let (x, w) = column();
    let y = body_top();
    let half = (w - GAP) * 0.5;
    let rx = x + half + GAP;
    let grid = |n: usize, cols: usize| HEAD + n.div_ceil(cols) as f32 * ROW + 8.0;
    let startup = Rect::new(x, y, half, 96.0);
    let recent = Rect::new(rx, y, half, 96.0);
    let cards = Rect::new(x, startup.bottom() + GAP, half, grid(CARD_COUNT, 2));
    let quick = Rect::new(rx, cards.y, half, cards.h);
    let cols = if w >= 1000.0 { 4 } else { 3 };
    let favourites = Rect::new(x, cards.bottom() + GAP, w, grid(SECTION_IDS.len(), cols));
    let pins = st.pinned.len().clamp(1, PINS + 1) as f32;
    let h = (HEAD + pins * 30.0 + 8.0).max(122.0);
    let pinned = Rect::new(x, favourites.bottom() + GAP, half, h);
    let library = Rect::new(rx, pinned.y, half, h);
    Plan {
        startup,
        recent,
        cards,
        quick,
        favourites,
        pinned,
        library,
    }
}

fn toggles(r: Rect, cols: usize, i: usize) -> Rect {
    let c = cell(
        (r.x + PAD - 2.0, r.w - 2.0 * PAD + 4.0),
        cols,
        4.0,
        0.0,
        ROW,
        i,
    );
    Rect::new(c.x, r.y + HEAD + (i / cols) as f32 * ROW, c.w, ROW - 2.0)
}

pub(crate) fn controls(st: &DashboardState) -> Vec<Ctl> {
    use CtlLook as L;
    use DashAction as A;
    let p = plan(st);
    let mut v = vec![Ctl::new(
        "Show Dashboard on Startup",
        A::ToggleStartup,
        Rect::new(
            p.startup.x + PAD - 2.0,
            p.startup.y + HEAD,
            p.startup.w - 2.0 * PAD,
            28.0,
        ),
        L::Toggle,
    )
    .on(st.show_on_startup)];
    let r = p.recent;
    for (d, label, dx) in [(-1, "-", 116.0), (1, "+", 38.0)] {
        v.push(Ctl::new(
            label,
            A::RecentCount(d),
            Rect::new(r.right() - dx, r.y + 3.0, 32.0, 25.0),
            L::Button,
        ));
    }
    v.push(
        Ctl::new(
            "Compact layout: smaller covers and gaps",
            A::ToggleLayout,
            Rect::new(r.x + PAD - 2.0, r.y + HEAD, r.w - 2.0 * PAD, 28.0),
            L::Toggle,
        )
        .on(st.compact),
    );
    for (i, name) in CARD_NAMES.iter().enumerate() {
        v.push(
            Ctl::new(*name, A::ToggleCard(i), toggles(p.cards, 2, i), L::Toggle).on(st.cards[i]),
        );
    }
    for (i, id) in QUICK_IDS.iter().enumerate() {
        v.push(
            Ctl::new(
                QUICK_LABELS[i].0,
                A::ToggleQuick(i),
                toggles(p.quick, 2, i),
                L::Toggle,
            )
            .on(st.quick.iter().any(|q| q == id)),
        );
    }
    let cols = if column().1 >= 1000.0 { 4 } else { 3 };
    for (i, id) in SECTION_IDS.iter().enumerate() {
        v.push(
            Ctl::new(
                NAV_ITEMS[i].0,
                A::ToggleFavorite(i),
                toggles(p.favourites, cols, i),
                L::Toggle,
            )
            .on(st.favorite_sections.iter().any(|f| f == id)),
        );
    }
    v.push(
        Ctl::new(
            "Unpin all",
            A::UnpinAll,
            Rect::new(p.pinned.right() - 96.0, p.pinned.y + 3.0, 90.0, 25.0),
            L::Button,
        )
        .enabled(!st.pinned.is_empty()),
    );
    for i in 0..st.pinned.len().min(PINS) {
        let r = pin_row(p.pinned, i);
        v.push(
            Ctl::new(
                "Unpin",
                A::Unpin(i),
                Rect::new(r.right() - 34.0, r.y, 34.0, r.h),
                L::Star,
            )
            .on(true),
        );
    }
    let l = p.library;
    v.push(Ctl::new(
        "Choose...",
        A::ChooseLibraryFolder,
        Rect::new(l.x + PAD, l.y + 82.0, 110.0, 28.0),
        L::Button,
    ));
    v.push(
        Ctl::new(
            "Clear",
            A::ClearLibraryFolder,
            Rect::new(l.x + PAD + 118.0, l.y + 82.0, 90.0, 28.0),
            L::Button,
        )
        .enabled(st.library_root.is_some()),
    );
    v
}

fn pin_row(r: Rect, i: usize) -> Rect {
    Rect::new(
        r.x + 8.0,
        r.y + HEAD - 2.0 + i as f32 * 30.0,
        r.w - 16.0,
        28.0,
    )
}

pub(crate) fn bottom(st: &DashboardState) -> f32 {
    plan(st).library.bottom()
}

pub(crate) fn draw(k: &mut Kit, st: &DashboardState) {
    let p = plan(st);
    for (r, title) in [
        (p.startup, "Startup"),
        (p.recent, "Recent projects shown"),
        (p.cards, "Cards on Home"),
        (p.quick, "Quick access on Home"),
        (p.favourites, "Favourite sections (first in the navigation)"),
        (p.pinned, "Pinned projects"),
        (p.library, "Projects library folder"),
    ] {
        k.card(r);
        k.title(r, title);
    }
    let t = if st.show_on_startup {
        "ON: YamAarStudio starts on the Dashboard."
    } else {
        "OFF: YamAarStudio opens the last project (the Dashboard when there is none)."
    };
    let r = p.startup;
    k.left(
        false,
        t,
        r.x + PAD,
        r.y + 71.0,
        r.w - 2.0 * PAD,
        T_SMALL,
        k.p.text_dim,
    );
    let r = p.recent;
    k.text(
        true,
        &st.recent_count.to_string(),
        Rect::new(r.right() - 84.0, r.y + 3.0, 46.0, 25.0),
        T_TITLE,
        Justify::Centre,
        k.p.text,
    );
    let t = "Home lists this many projects; Open Project shows them all.";
    k.left(
        false,
        t,
        r.x + PAD,
        r.y + 71.0,
        r.w - 2.0 * PAD,
        T_SMALL,
        k.p.text_dim,
    );
    let r = p.pinned;
    if st.pinned.is_empty() {
        let t = "No pinned projects. Pin projects with the star on their cover on Home.";
        let area = Rect::new(r.x + PAD, r.y + HEAD + 2.0, r.w - 2.0 * PAD, 44.0);
        k.para(t, area, T_BODY, 2, k.p.text_dim);
    }
    for (i, (name, _)) in st.pinned.iter().take(PINS).enumerate() {
        let b = pin_row(r, i);
        let band = Rect::new(b.x + 8.0, b.y + 5.0, 3.0, b.h - 10.0);
        k.c.fill_rounded_rect(band, 1.5, kit::project_colour(name));
        let t = Rect::new(b.x + 20.0, b.y, b.w - 60.0, b.h);
        k.text(false, name, t, T_BODY, Justify::Left, k.p.text);
    }
    if st.pinned.len() > PINS {
        let b = pin_row(r, PINS);
        let t = format!("and {} more on Home", st.pinned.len() - PINS);
        k.left(false, &t, b.x + 8.0, b.y + 4.0, b.w, T_SMALL, k.p.text_dim);
    }
    let r = p.library;
    let t = st.library_root.as_deref().unwrap_or(
        "Not set. Projects are found beside the ones opened recently; a library folder adds its own.",
    );
    let area = Rect::new(r.x + PAD, r.y + HEAD + 2.0, r.w - 2.0 * PAD, 40.0);
    k.para(t, area, T_BODY, 2, k.p.text_dim);
}
