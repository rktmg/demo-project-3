//! The navigation, drawn as the workspace's sidebar: the logo and the open project's name as in the header, the title strip,
//! and the eleven sections as rows of the Browser (favourites first). At the foot are the open project and the way back
//! to the workspace. In a narrow window it is the workspace's rail of icons; the tips name them.

use super::kit::{Kit, STRIP, T_BODY, T_SMALL};
use super::surface::{nav_w, rail, size, BAR_H};
use super::{nav_order, DashboardState, NAV_ITEMS, SECTION_IDS};
use crate::controls;
use crate::glyphs::{draw_icon_button, Glyph, IconButtonState};
use crate::palette::{icon, space};
use yamaar_gfx::Rect;

/// The rows and the rail's plates are as far apart as the workspace's.
const ROW: f32 = 32.0;
const RAIL_PITCH: f32 = icon::PLATE + space::XS;
/// Between the list and the block at the foot.
const FOOT_H: f32 = 108.0;

/// The rectangle of the navigation row at `slot` (its position in the list, not its page).
pub fn nav_slot_rect(slot: usize) -> Rect {
    let i = slot as f32;
    if rail() {
        let top = BAR_H + 6.0;
        return Rect::new(5.0, top + i * RAIL_PITCH, icon::PLATE, icon::PLATE);
    }
    let top = BAR_H + STRIP + 6.0;
    Rect::new(space::S, top + i * ROW, nav_w() - 2.0 * space::S, 30.0)
}

pub fn back_button() -> Rect {
    if rail() {
        return Rect::new(5.0, size().1 - 40.0, icon::PLATE, icon::PLATE);
    }
    Rect::new(space::M, size().1 - 44.0, nav_w() - 2.0 * space::M, 32.0)
}

/// The open project above the back button (a press goes to it, like the button).
fn project_card() -> Rect {
    let b = back_button();
    Rect::new(b.x, b.y - 54.0, b.w, 46.0)
}

/// Sections that belong together: making music, the state and the help, the program.
fn group(page: usize) -> usize {
    match page {
        0..=4 => 0,
        5 | 6 => 1,
        _ => 2,
    }
}

pub(super) fn draw(k: &mut Kit, st: &DashboardState) {
    let (w, h) = (nav_w(), size().1);
    let p = k.p;
    let ground = if rail() { p.panel_sunken } else { p.panel };
    k.c.fill_rect(Rect::new(0.0, 0.0, w, h), ground);
    k.bar(Rect::new(0.0, 0.0, w, BAR_H));
    k.c.fill_rect(Rect::new(w - 1.0, 0.0, 1.0, h), p.border);
    let order = nav_order(&st.favorite_sections);
    if rail() {
        controls::draw_logo(k.c, p, k.f, Rect::new(8.0, 12.0, 28.0, 28.0));
        for (slot, &page) in order.iter().enumerate() {
            let b = nav_slot_rect(slot);
            let look = IconButtonState {
                on: page == st.page,
                enabled: true,
                hover: k.over(b),
                ..Default::default()
            };
            draw_icon_button(k.c, p, b, NAV_ITEMS[page].1, look);
        }
        let b = back_button();
        k.primary(b, "", true);
        k.glyph(Glyph::Left, b.inflate(-9.0), k.p.ink_on(k.p.accent));
        return;
    }
    controls::draw_logo(k.c, p, k.f, Rect::new(11.0, 12.0, 28.0, 28.0));
    k.left(true, "YamAarStudio", 50.0, 8.0, w - 58.0, T_BODY, p.text);
    let line = if st.unsaved {
        "Unsaved changes"
    } else {
        "All changes saved"
    };
    k.left(false, line, 50.0, 26.0, w - 58.0, T_SMALL, p.text_dim);
    k.title(Rect::new(0.0, BAR_H, w - 1.0, 100.0), "Dashboard");
    for (slot, &page) in order.iter().enumerate() {
        let r = nav_slot_rect(slot);
        row(k, st, r, page);
        // a line where another group of sections begins
        let next = order.get(slot + 1);
        let favourite = |q: usize| st.favorite_sections.iter().any(|f| f == SECTION_IDS[q]);
        if next.is_some_and(|&n| group(n) != group(page) || favourite(n) != favourite(page)) {
            let line = Rect::new(r.x + 4.0, r.bottom(), r.w - 8.0, 1.0);
            k.c.fill_rect(line, p.line());
        }
    }
    foot(k, st);
}

fn row(k: &mut Kit, st: &DashboardState, r: Rect, page: usize) {
    let (name, g) = NAV_ITEMS[page];
    let (on, hot) = (page == st.page, k.over(r));
    let label = crate::i18n::tr(name);
    controls::draw_side_row(k.c, k.p, k.f, r, Some(g), &label, on, hot);
    if st.favorite_sections.iter().any(|f| f == SECTION_IDS[page]) {
        k.star(r.right() - 14.0, r.y + r.h * 0.5, true);
    }
}

fn foot(k: &mut Kit, st: &DashboardState) {
    let (w, h) = (nav_w(), size().1);
    let p = k.p;
    k.c.fill_rect(Rect::new(0.0, h - FOOT_H, w - 1.0, 1.0), p.line());
    let r = project_card();
    k.row_wash(r, false);
    let map = Rect::new(r.x, r.y + 5.0, 50.0, 36.0);
    k.cover(map, st.open_summary.as_ref());
    let (x, w) = (map.right() + 10.0, r.right() - map.right() - 12.0);
    k.left(true, &st.project_name, x, r.y + 5.0, w, T_BODY, p.text);
    let (line, col) = if st.unsaved {
        ("Unsaved changes", p.warn)
    } else {
        ("Open now", p.text_dim)
    };
    k.left(false, line, x, r.y + 23.0, w, T_SMALL, col);
    k.primary(back_button(), "Back to Workspace", true);
}
