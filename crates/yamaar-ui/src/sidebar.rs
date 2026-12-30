//! The left side: 44 px icon rail (7 pages + Dashboard, raised plates carrying solid glyphs) and the page beside it.
//! STATUS: the rail, the Browser page (title, search, 12 category rows, lists, preview player with Loop), the page titles
//! (PROJECTS / INSTRUMENTS / EFFECTS / SAMPLES / BROWSER), the sort and category chips, the "Add to selected track" button,
//! the collapse chevron and the rail-press rule are drawn here; their behaviour is `app/browser_ui.rs` and
//! `app/settings_ui.rs`. Settings and Render are `settings/` and `render_page/`.
//! Which pages exist and what each button does is listed in `docs/SIDEBAR_TRACEABILITY.md`.

use crate::glyphs::{
    draw as draw_glyph, point_hovers, push_poly, rounded_poly, stroke_outline, Glyph, Look,
};
use crate::lcd::{draw_text, Justify, UiFonts};
use crate::material::{self, Depth, Style, Tone};
use crate::palette::{radius, Palette, ThemeState};
use yamaar_gfx::{Canvas, Path, Point, Rect};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Page {
    Browser,
    Projects,
    Instrument,
    Effect,
    Sample,
    Render,
    Setting,
    Dashboard,
}

pub const RAIL_PAGES: [Page; 7] = [
    Page::Browser,
    Page::Projects,
    Page::Instrument,
    Page::Effect,
    Page::Sample,
    Page::Render,
    Page::Setting,
];

pub const BROWSER_SECTIONS: [&str; 12] = [
    "Home",
    "Favorites",
    "Instruments",
    "Effects",
    "Samples",
    "Packs",
    "Desktop",
    "Files",
    "Templates",
    "Demo Projects",
    "Recordings",
    "Browser Settings",
];

/// Browser section behind each rail page (`SideBrowser` pages): Instruments, Effects, Samples and Projects are the
/// Browser's own categories; the Browser button is the Home page with every category closed.
pub const SECTION_INSTRUMENTS: usize = 2;
pub const SECTION_EFFECTS: usize = 3;
pub const SECTION_SAMPLES: usize = 4;
pub const SECTION_PROJECTS: usize = 9;
pub const SECTION_FILES: usize = 7;

/// The category a rail button opens (`None`: the Browser button, categories closed).
pub fn section_of_page(page: Page) -> Option<usize> {
    match page {
        Page::Instrument => Some(SECTION_INSTRUMENTS),
        Page::Effect => Some(SECTION_EFFECTS),
        Page::Sample => Some(SECTION_SAMPLES),
        Page::Projects => Some(SECTION_PROJECTS),
        _ => None,
    }
}

/// The rail page that is showing: Settings and Render are pages of their own, the Browser's open category names the rest.
pub fn shown_page(page: Page, open: Option<usize>) -> Page {
    match page {
        Page::Setting | Page::Render => page,
        _ => match open {
            Some(SECTION_INSTRUMENTS) => Page::Instrument,
            Some(SECTION_EFFECTS) => Page::Effect,
            Some(SECTION_SAMPLES) => Page::Sample,
            Some(SECTION_PROJECTS) => Page::Projects,
            _ => Page::Browser,
        },
    }
}

/// The page title strip (drawn uppercase).
pub fn page_title(page: Page) -> &'static str {
    match page {
        Page::Projects => "PROJECTS",
        Page::Instrument => "INSTRUMENTS",
        Page::Effect => "EFFECTS",
        Page::Sample => "SAMPLES",
        Page::Render => "RENDER",
        Page::Setting => "SETTINGS",
        _ => "BROWSER",
    }
}

/// The sort and category chips at the right end of the page title strip (Instruments, Effects, Samples).
pub fn filter_chips(area: Rect) -> (Rect, Rect) {
    let right = area.right() - 8.0;
    let cat = Rect::new(right - 84.0, area.y + 5.0, 84.0, 20.0);
    let sort = Rect::new(cat.x - 4.0 - 84.0, area.y + 5.0, 84.0, 20.0);
    (sort, cat)
}

/// The collapse / expand button at the foot of the rail (the chevron of the original).
pub fn collapse_button_rect(rail: Rect) -> Rect {
    Rect::new(rail.x, rail.bottom() - 45.0, 44.0, 45.0)
}

/// Volume slider geometry of the card with the Loop toggle (`pb.x` relative start, track length).
pub const LOOP_SLIDER_X: f32 = 174.0 + 8.0;
pub const LOOP_SPAN: f32 = 58.0;

struct G<'a> {
    c: &'a mut Canvas,
    o: Point,
    u: f32,
}
impl G<'_> {
    fn at(&self, x: f32, y: f32) -> (f32, f32) {
        (self.o.x + x * self.u, self.o.y + y * self.u)
    }
    fn poly(&self, pts: &[(f32, f32)], r: f32) -> Path {
        let d: Vec<(f32, f32)> = pts.iter().map(|&(x, y)| self.at(x, y)).collect();
        rounded_poly(&d, r * self.u)
    }
    fn rr(&self, x: f32, y: f32, w: f32, h: f32, r: f32) -> Path {
        let mut p = Path::new();
        p.add_rounded_rect(
            Rect::new(
                self.o.x + x * self.u,
                self.o.y + y * self.u,
                w * self.u,
                h * self.u,
            ),
            r * self.u,
        );
        p
    }
}

/// The part of a form that lies behind.
fn back_tone(p: &Palette, t: &Tone) -> Tone {
    let base = t.base.interpolated_with(p.panel_sunken, 0.42);
    Tone {
        light: base.brighter(0.2),
        base,
        dark: base.darker(0.2),
        rim: t.rim,
    }
}

fn rail_glyph(c: &mut Canvas, p: &Palette, page: Page, o: Point, u: f32, t: &Tone) {
    let recess = p.panel_sunken;
    let back = back_tone(p, t);
    let g = G { c, o, u };
    match page {
        Page::Browser => {
            // folder back with tab (quadratic corners)
            let mut rear = Path::new();
            let a = |x: f32, y: f32| g.at(x, y);
            let s = a(3.0, 7.0);
            rear.move_to(s.0, s.1);
            let l = a(3.0, 5.2);
            rear.line_to(l.0, l.1);
            let (q, e) = (a(3.0, 4.0), a(4.2, 4.0));
            rear.quad_to(q.0, q.1, e.0, e.1);
            for (x, y) in [(9.0, 4.0), (11.0, 6.0), (19.8, 6.0)] {
                let v = a(x, y);
                rear.line_to(v.0, v.1);
            }
            let (q, e) = (a(21.0, 6.0), a(21.0, 7.2));
            rear.quad_to(q.0, q.1, e.0, e.1);
            for (x, y) in [(21.0, 18.0), (3.0, 18.0)] {
                let v = a(x, y);
                rear.line_to(v.0, v.1);
            }
            rear.close();
            material::solid(g.c, &rear, &back, u, 0.6);
            // a sheet sticking out
            g.c.fill_rounded_rect(
                Rect::new(o.x + 5.5 * u, o.y + 6.6 * u, 12.5 * u, 6.0 * u),
                0.8 * u,
                recess,
            );
            g.c.fill_rect_aa(
                Rect::new(o.x + 7.0 * u, o.y + 8.4 * u, 8.5 * u, 0.9 * u),
                back.base,
            );
            // front flap
            let mut front = Path::new();
            let a = |x: f32, y: f32| g.at(x, y);
            let s = a(2.2, 11.0);
            front.move_to(s.0, s.1);
            for (x, y) in [(21.8, 10.2), (20.6, 19.2)] {
                let v = a(x, y);
                front.line_to(v.0, v.1);
            }
            let (q, e) = (a(20.5, 20.2), a(19.4, 20.2));
            front.quad_to(q.0, q.1, e.0, e.1);
            let v = a(4.4, 20.2);
            front.line_to(v.0, v.1);
            let (q, e) = (a(3.4, 20.2), a(3.3, 19.2));
            front.quad_to(q.0, q.1, e.0, e.1);
            front.close();
            material::solid(g.c, &front, t, u, 1.0);
        }
        Page::Projects => {
            let diamond = |g: &G, dy: f32| {
                g.poly(
                    &[
                        (12.0, 3.0 + dy),
                        (21.5, 8.0 + dy),
                        (12.0, 13.0 + dy),
                        (2.5, 8.0 + dy),
                    ],
                    1.2,
                )
            };
            let d1 = diamond(&g, 8.0);
            material::solid(g.c, &d1, &back, u, 0.4);
            let d2 = diamond(&g, 4.0);
            g.c.stroke_path(&d2, 1.6 * u, recess);
            material::solid(g.c, &d2, &back, u, 0.5);
            let d3 = diamond(&g, 0.0);
            g.c.stroke_path(&d3, 1.6 * u, recess);
            material::solid(g.c, &d3, t, u, 1.0);
        }
        Page::Instrument => {
            let body = g.rr(2.0, 4.5, 20.0, 15.5, 2.0);
            material::solid(g.c, &body, &back, u, 1.0);
            g.c.fill_rounded_rect(
                Rect::new(o.x + 3.0 * u, o.y + 5.5 * u, 18.0 * u, 13.5 * u),
                1.2 * u,
                recess,
            );
            let kw = 18.0 * u / 5.0;
            for i in 0..5 {
                let (x0, y0, w, h) = (
                    o.x + 3.0 * u + i as f32 * kw + 0.35 * u,
                    o.y + 5.5 * u,
                    kw - 0.7 * u,
                    13.5 * u,
                );
                g.c.fill_rounded_rect(Rect::new(x0, y0, w, h), 0.9 * u, t.base);
            }
            for i in [1usize, 2, 4] {
                let (x0, y0, w, h) = (
                    o.x + 3.0 * u + i as f32 * kw - 1.1 * u,
                    o.y + 5.5 * u,
                    2.2 * u,
                    8.0 * u,
                );
                g.c.fill_rounded_rect(Rect::new(x0, y0, w, h), 0.7 * u, recess);
            }
        }
        Page::Effect => {
            let (cx, cy) = g.at(12.0, 12.5);
            let arc = |from_deg: f32, to_deg: f32| -> Vec<(f32, f32)> {
                let (f, t2) = (from_deg.to_radians(), to_deg.to_radians());
                (0..=40)
                    .map(|i| {
                        let a = f + (t2 - f) * i as f32 / 40.0;
                        (cx + 10.0 * u * a.sin(), cy - 10.0 * u * a.cos())
                    })
                    .collect()
            };
            let track = stroke_outline(&arc(-135.0, 135.0), 1.0 * u, false);
            g.c.fill_path(&track, back.base);
            let active = stroke_outline(&arc(-135.0, 55.0), 1.0 * u, false);
            g.c.fill_path(&active, t.base);
            let mut knob = Path::new();
            knob.add_ellipse(Rect::new(cx - 6.6 * u, cy - 6.6 * u, 13.2 * u, 13.2 * u));
            material::solid(g.c, &knob, t, u, 1.0);
            g.c.draw_line(
                Point::new(cx + 0.4 * u, cy - 0.6 * u),
                Point::new(cx + 2.9 * u, cy - 3.3 * u),
                1.7 * u,
                recess,
            );
        }
        Page::Sample => {
            for (i, h) in [4.0f32, 8.0, 12.0, 7.0, 13.0, 9.0, 5.0].iter().enumerate() {
                let hh = h * u;
                let x = o.x + (3.2 + i as f32 * 2.55) * u;
                let mut bar = Path::new();
                bar.add_rounded_rect(
                    Rect::new(x, o.y + 12.0 * u - hh * 0.5, 1.7 * u, hh),
                    0.85 * u,
                );
                material::solid(g.c, &bar, t, u, 0.5);
            }
        }
        Page::Render => {
            let tray = g.poly(
                &[
                    (3.0, 13.5),
                    (3.0, 19.0),
                    (5.0, 21.0),
                    (19.0, 21.0),
                    (21.0, 19.0),
                    (21.0, 13.5),
                    (18.6, 13.5),
                    (18.6, 18.6),
                    (5.4, 18.6),
                    (5.4, 13.5),
                ],
                0.8,
            );
            material::solid(g.c, &tray, &back, u, 0.7);
            let arrow = g.poly(
                &[
                    (10.4, 2.5),
                    (13.6, 2.5),
                    (13.6, 9.2),
                    (17.0, 9.2),
                    (12.0, 15.2),
                    (7.0, 9.2),
                    (10.4, 9.2),
                ],
                0.7,
            );
            material::solid(g.c, &arrow, t, u, 1.0);
        }
        Page::Setting => {
            let (cx, cy) = g.at(12.0, 12.0);
            let mut gear = Path::new();
            let disc: Vec<(f32, f32)> = (0..40)
                .map(|k| {
                    let a = k as f32 / 40.0 * std::f32::consts::TAU;
                    (cx + 7.4 * u * a.cos(), cy + 7.4 * u * a.sin())
                })
                .collect();
            push_poly(&mut gear, &disc);
            for i in 0..8 {
                let a = (45.0f32 * i as f32).to_radians();
                let (sa, ca) = a.sin_cos();
                let rect: Vec<(f32, f32)> =
                    [(-1.9f32, -10.6f32), (1.9, -10.6), (1.9, -5.6), (-1.9, -5.6)]
                        .iter()
                        .map(|&(tx, ty)| {
                            (cx + (tx * ca - ty * sa) * u, cy + (tx * sa + ty * ca) * u)
                        })
                        .collect();
                push_poly(&mut gear, &rect);
            }
            material::solid(g.c, &gear, t, u, 1.0);
            let mut hole = Path::new();
            hole.add_ellipse(Rect::new(cx - 3.4 * u, cy - 3.4 * u, 6.8 * u, 6.8 * u));
            g.c.fill_path(&hole, recess);
        }
        Page::Dashboard => {
            let roof = g.poly(
                &[
                    (12.0, 2.8),
                    (22.0, 11.4),
                    (19.6, 11.4),
                    (12.0, 5.2),
                    (4.4, 11.4),
                    (2.0, 11.4),
                ],
                0.0,
            );
            material::solid(g.c, &roof, t, u, 1.0);
            let body = g.poly(
                &[
                    (5.6, 10.6),
                    (12.0, 5.6),
                    (18.4, 10.6),
                    (18.4, 21.0),
                    (5.6, 21.0),
                ],
                0.8,
            );
            material::solid(g.c, &body, &back, u, 0.8);
            let mut door = Path::new();
            door.add_rounded_rect(
                Rect::new(o.x + 10.0 * u, o.y + 14.0 * u, 4.0 * u, 7.0 * u),
                0.8 * u,
            );
            g.c.fill_path(&door, recess);
        }
    }
}

/// One rail button (34 x 34): the glyph, on a plate while it is chosen or under the pointer.
pub fn draw_rail_button(
    c: &mut Canvas,
    p: &Palette,
    page: Page,
    b: Rect,
    selected: bool,
    enabled: bool,
) {
    draw_rail_button_ex(c, p, page, b, selected, enabled, None);
}

/// `draw_rail_button` with the pointer's window-space position, for hover feedback.
pub fn draw_rail_button_ex(
    c: &mut Canvas,
    p: &Palette,
    page: Page,
    b: Rect,
    selected: bool,
    enabled: bool,
    hover_pos: Option<(f32, f32)>,
) {
    let st = Style { selected, enabled };
    let area = b.inflate(-1.0);
    let hover = point_hovers(hover_pos, b, enabled);
    let (origin, u) = if selected || hover {
        material::draw_plate_ex(c, p, area, st, Depth::FULL, hover)
    } else {
        material::plate_glyph(area, Depth::FULL)
    };
    #[cfg(feature = "layout-trace")]
    crate::glyphs::trace::note(
        c,
        format!("rail {page:?}"),
        Rect::new(origin.x, origin.y, u * 24.0, u * 24.0),
    );
    let tone = material::flat_tone(
        if selected {
            p.accent_text()
        } else {
            p.text_soft()
        },
        enabled,
    );
    rail_glyph(c, p, page, origin, u, &tone);
}

/// The icon rail: sunken column with a border on its right edge, 7 page buttons and the Dashboard button.
pub fn draw_rail(c: &mut Canvas, p: &Palette, rect: Rect, selected: Option<Page>) {
    draw_rail_ex(c, p, rect, selected, None);
}

/// `draw_rail` with the pointer's window-space position, for hover feedback.
pub fn draw_rail_ex(
    c: &mut Canvas,
    p: &Palette,
    rect: Rect,
    selected: Option<Page>,
    hover_pos: Option<(f32, f32)>,
) {
    c.fill_rect(rect, p.panel_sunken);
    c.fill_rect(Rect::new(rect.right() - 1.0, rect.y, 1.0, rect.h), p.line());
    let (x, mut y) = (rect.x + 5.0, rect.y + 6.0);
    for page in RAIL_PAGES
        .iter()
        .copied()
        .chain(std::iter::once(Page::Dashboard))
    {
        draw_rail_button_ex(
            c,
            p,
            page,
            Rect::new(x, y, 34.0, 34.0),
            selected == Some(page),
            true,
            hover_pos,
        );
        y += 38.0;
    }
}

fn section_glyph(i: usize) -> Option<Glyph> {
    Some(match i {
        0 => Glyph::Home,
        2 => Glyph::Instruments,
        3 => Glyph::Effects,
        4 => Glyph::Samples,
        5 => Glyph::AddFolder,
        6 => Glyph::Expand,
        7 => Glyph::OpenFile,
        8 => Glyph::NewFile,
        9 => Glyph::Projects,
        10 => Glyph::Record,
        11 => Glyph::Settings,
        _ => return None,
    })
}

/// One category row (30 px high) in its section's hue; the last one (Browser Settings) has none.
pub fn draw_chip(
    c: &mut Canvas,
    p: &Palette,
    f: &UiFonts,
    b: Rect,
    index: usize,
    selected: bool,
    hover: bool,
) {
    crate::controls::draw_side_row(
        c,
        p,
        f,
        b,
        section_glyph(index),
        BROWSER_SECTIONS[index],
        selected,
        hover,
    );
}

/// The recessed search field (radius 7) with an inner top shade and a hairline highlight, plus its icon and prompt.
pub fn draw_search(c: &mut Canvas, p: &Palette, f: &UiFonts, b: Rect) {
    crate::controls::draw_well(c, p, b, p.border);
    crate::controls::draw_magnifier(c, p, Point::new(b.x + 16.0, b.y + 16.0));
    draw_text(
        c,
        &f.regular,
        "Search instruments, effects, sampl\u{2026}",
        Rect::new(b.x + 34.0, b.y, b.w - 40.0, b.h),
        13.0,
        Justify::Left,
        p.text_dim,
    );
}

/// The whole side area `Rect(0, y, 320, h)`: rail, page title bar, search field, 12 category rows, neutral hint.
pub fn draw_side_browser(
    c: &mut Canvas,
    p: &Palette,
    t: &ThemeState,
    f: &UiFonts,
    area: Rect,
    selected_section: Option<usize>,
) {
    let st = crate::browser::BrowserState {
        open: selected_section,
        ..Default::default()
    };
    draw_side_browser_ex(c, p, t, f, area, &st, None);
}

fn row_glyph(kind: &str, section: usize) -> Glyph {
    match kind {
        "folder" | "pack" | "group" | "missing" => Glyph::Folder,
        "builtin" | "plugin" => {
            if section == 2 {
                Glyph::Instruments
            } else {
                Glyph::Effects
            }
        }
        "template" => Glyph::NewFile,
        "demo" | "project" => Glyph::Projects,
        "recording" => Glyph::Record,
        "file" => Glyph::OpenFile,
        "action" => Glyph::AddFolder,
        _ => Glyph::Samples,
    }
}

/// The Browser with its state: accordion (the open category's list sits under its row), search text, selection, drag.
/// `hover_pos` is `StudioState::hover_pos` (window-space; `None` while the pointer is outside the window).
pub fn draw_side_browser_ex(
    c: &mut Canvas,
    p: &Palette,
    t: &ThemeState,
    f: &UiFonts,
    area: Rect,
    st: &crate::browser::BrowserState,
    hover_pos: Option<(f32, f32)>,
) {
    use crate::browser::{BrowserLayout, ROW_H};
    draw_rail_ex(
        c,
        p,
        Rect::new(area.x, area.y, 44.0, area.h),
        Some(shown_page(Page::Browser, st.open)),
        hover_pos,
    );
    let panel = Rect::new(area.x + 44.0, area.y, area.w - 44.0, area.h);
    c.fill_rect(panel, p.panel);
    crate::controls::draw_strip(
        c,
        p,
        f,
        panel,
        page_title(shown_page(Page::Browser, st.open)),
    );
    if crate::browser::has_filters(st.open) {
        let (sort, cat) = filter_chips(area);
        crate::controls::draw_text_button_sized(
            c,
            p,
            f,
            sort,
            &format!("Sort: {}", crate::browser::SORT_NAMES[st.sort.min(3)]),
            st.sort != 0,
            p.accent,
            point_hovers(hover_pos, sort, true),
            false,
            true,
            10.5,
        );
        crate::controls::draw_text_button_sized(
            c,
            p,
            f,
            cat,
            st.category.as_deref().unwrap_or("All categories"),
            st.category.is_some(),
            p.accent,
            point_hovers(hover_pos, cat, true),
            false,
            true,
            10.5,
        );
    }
    // everything that answers or is chosen is in the accent
    let col = t.palette().accent;
    let lay = BrowserLayout::for_state(area, st);
    draw_search(c, p, f, lay.search);
    if !st.search.is_empty() || st.search_focus {
        // cover the prompt with the typed text (or an empty field while focused)
        let fr = lay.search.inflate(-1.0);
        c.fill_rounded_rect(
            Rect::new(fr.x + 28.0, fr.y + 2.0, fr.w - 32.0, fr.h - 4.0),
            radius::SMALL,
            p.panel_sunken,
        );
        let txt = if st.search_focus {
            format!("{}|", st.search)
        } else {
            st.search.clone()
        };
        draw_text(
            c,
            &f.regular,
            &txt,
            Rect::new(
                lay.search.x + 34.0,
                lay.search.y,
                lay.search.w - 66.0,
                lay.search.h,
            ),
            13.0,
            Justify::Left,
            p.text,
        );
        if !st.search.is_empty() {
            let cl = lay.clear;
            let (cx, cy) = (cl.x + cl.w * 0.5, cl.y + cl.h * 0.5);
            c.draw_line(
                Point::new(cx - 4.0, cy - 4.0),
                Point::new(cx + 4.0, cy + 4.0),
                1.4,
                p.text_dim,
            );
            c.draw_line(
                Point::new(cx - 4.0, cy + 4.0),
                Point::new(cx + 4.0, cy - 4.0),
                1.4,
                p.text_dim,
            );
        }
        if st.search_focus {
            c.stroke_rounded_rect(lay.search.inflate(-0.5), radius::FIELD, 1.5, col);
        }
    }
    for i in 0..12 {
        let hover = point_hovers(hover_pos, lay.chips[i], true);
        draw_chip(c, p, f, lay.chips[i], i, st.open == Some(i), hover);
        if st.open == Some(i) {
            if let (Some(cb), Some(l)) = (lay.content, lay.list) {
                c.fill_rounded_rect(cb, radius::CONTROL, p.panel_sunken);
                c.stroke_rounded_rect(cb.inflate(-0.5), radius::CONTROL, 1.0, p.line());
                if let Some(strip) = lay.crumbs {
                    // Files: the breadcrumb. Every segment but the last leads to a real folder when clicked.
                    let boxes = crate::browser::crumb_boxes(strip, &st.crumbs());
                    for (n, bx) in boxes.iter().enumerate() {
                        if n > 0 {
                            draw_text(
                                c,
                                &f.regular,
                                ">",
                                Rect::new(bx.rect.x - 12.0, bx.rect.y, 12.0, bx.rect.h),
                                11.0,
                                Justify::Centre,
                                p.text_dim,
                            );
                        }
                        if !bx.last {
                            c.fill_rounded_rect(
                                bx.rect.inflate(-1.0),
                                radius::SMALL,
                                col.with_alpha_f(0.14),
                            );
                        }
                        draw_text(
                            c,
                            if bx.last { &f.bold } else { &f.regular },
                            &bx.text,
                            bx.rect,
                            11.0,
                            Justify::Centre,
                            if bx.last { p.text } else { p.accent_text() },
                        );
                    }
                    c.fill_rect(
                        Rect::new(strip.x + 2.0, strip.bottom() + 0.5, strip.w - 4.0, 1.0),
                        p.line(),
                    );
                }
                if i == crate::browser::SETTINGS {
                    let sl = crate::browser::SettingsLayout::new(l);
                    c.fill_rounded_rect(sl.field, radius::SMALL, p.panel);
                    c.stroke_rounded_rect(
                        sl.field,
                        radius::SMALL,
                        if st.path_focus { 1.5 } else { 1.0 },
                        if st.path_focus { p.accent } else { p.border },
                    );
                    let ptxt = if st.path_text.is_empty() && !st.path_focus {
                        "Type a folder path...".to_string()
                    } else if st.path_focus {
                        format!("{}|", st.path_text)
                    } else {
                        st.path_text.clone()
                    };
                    draw_text(
                        c,
                        &f.regular,
                        &ptxt,
                        Rect::new(sl.field.x + 8.0, sl.field.y, sl.field.w - 16.0, sl.field.h),
                        12.0,
                        Justify::Left,
                        if st.path_text.is_empty() && !st.path_focus {
                            p.text_dim
                        } else {
                            p.text
                        },
                    );
                    for (r, label) in [
                        (sl.add_samples, "Add Sample Folder"),
                        (sl.add_files, "Add to Files"),
                        (sl.remove, "Remove"),
                    ] {
                        crate::controls::draw_key(c, p, r, false);
                        draw_text(c, &f.regular, label, r, 11.0, Justify::Centre, p.text);
                    }
                    draw_text(
                        c,
                        &f.bold,
                        "SAMPLE FOLDERS AND FILES",
                        Rect::new(l.x + 2.0, sl.rows_y - 20.0, l.w - 4.0, 16.0),
                        10.0,
                        Justify::Left,
                        p.text_soft(),
                    );
                    c.save();
                    c.clip_rect(sl.list);
                    for (k, (path, root)) in st.folders.iter().enumerate() {
                        let r = Rect::new(
                            sl.list.x,
                            sl.list.y + k as f32 * crate::browser::SETTINGS_ROW_H,
                            sl.list.w,
                            crate::browser::SETTINGS_ROW_H,
                        );
                        if st.folder_sel == Some(k) {
                            c.fill_rounded_rect(
                                Rect::new(r.x + 1.0, r.y + 1.0, r.w - 2.0, r.h - 2.0),
                                radius::SMALL,
                                col.with_alpha_f(0.20),
                            );
                        }
                        draw_text(
                            c,
                            &f.regular,
                            &format!("{}  {}", if *root { "Files:" } else { "Samples:" }, path),
                            Rect::new(r.x + 8.0, r.y, r.w - 12.0, r.h),
                            11.0,
                            Justify::Left,
                            p.text,
                        );
                    }
                    if st.folders.is_empty() {
                        draw_text(
                            c,
                            &f.regular,
                            "No folders yet. Type a path and add it.",
                            Rect::new(sl.list.x + 2.0, sl.list.y + 4.0, sl.list.w - 4.0, 16.0),
                            11.0,
                            Justify::Left,
                            p.text_dim,
                        );
                    }
                    c.restore();
                } else if st.rows.is_empty() {
                    let (a, b) = (l.x + 11.0, l.y + 20.0);
                    draw_text(
                        c,
                        &f.regular,
                        &st.hint,
                        Rect::new(a, b, l.w - 22.0, l.h - 20.0),
                        11.0,
                        Justify::Centre,
                        p.text_dim,
                    );
                } else {
                    c.save();
                    c.clip_rect(l);
                    // tree connectors: under the rows, so text and triangles stay on top
                    let base = if matches!(i, 5..=7) { 8.0 } else { 0.0 };
                    let indent_of = |depth: u8| depth as f32 * 14.0 + base;
                    let row_mid = |k: usize| l.y + k as f32 * ROW_H - st.scroll + ROW_H * 0.5;
                    for link in crate::browser::tree_links(&st.rows) {
                        let Some(&last) = link.children.last() else {
                            continue;
                        };
                        let x = l.x + indent_of(st.rows[link.parent].depth);
                        let y0 = row_mid(link.parent) + 4.0;
                        let y1 = row_mid(last);
                        if y1 >= l.y && y0 <= l.bottom() && y1 > y0 {
                            c.fill_rect(Rect::new(x, y0, 1.0, y1 - y0), p.line());
                        }
                        for &child in &link.children {
                            let mid = row_mid(child);
                            if mid < l.y || mid > l.bottom() {
                                continue;
                            }
                            // the branch stops short of a folder's triangle (never through it) or of an icon
                            let child_row = &st.rows[child];
                            let tri_x = l.x + indent_of(child_row.depth);
                            let end = crate::browser::branch_end(
                                tri_x,
                                tri_x + 10.0,
                                child_row.is_folder(),
                            );
                            c.fill_rect(Rect::new(x, mid, (end - x).max(0.0), 1.0), p.line());
                        }
                    }
                    for (k, it) in st.rows.iter().enumerate() {
                        let y = l.y + k as f32 * ROW_H - st.scroll;
                        if y + ROW_H < l.y || y > l.bottom() {
                            continue;
                        }
                        let row = Rect::new(l.x, y, l.w, ROW_H);
                        if it.kind == "header" {
                            draw_text(
                                c,
                                &f.bold,
                                &it.name.to_uppercase(),
                                Rect::new(row.x + 10.0, row.bottom() - 18.0, row.w - 12.0, 16.0),
                                10.0,
                                Justify::Left,
                                p.text_soft(),
                            );
                            c.fill_rect(
                                Rect::new(row.x + 10.0, row.bottom() - 2.0, row.w - 18.0, 1.0),
                                p.line(),
                            );
                            continue;
                        }
                        // only the selected row gets a marker; other rows carry no edge mark
                        if st.selected == Some(k) {
                            c.fill_rounded_rect(
                                Rect::new(row.x + 2.0, row.y + 1.0, row.w - 4.0, row.h - 2.0),
                                radius::SMALL,
                                col.with_alpha_f(0.20),
                            );
                        }
                        let indent =
                            it.depth as f32 * 14.0 + if matches!(i, 5..=7) { 8.0 } else { 0.0 };
                        if it.is_folder() {
                            let open = st.open_folders.contains(&it.key);
                            let (ax, ay, s6) = (
                                row.x + indent,
                                row.y + row.h * 0.5,
                                crate::browser::DISCLOSURE_HALF,
                            );
                            let mut tri = Path::new();
                            if open {
                                tri.move_to(ax - s6, ay - s6 * 0.6);
                                tri.line_to(ax + s6, ay - s6 * 0.6);
                                tri.line_to(ax, ay + s6 * 0.8);
                            } else {
                                tri.move_to(ax - s6 * 0.6, ay - s6);
                                tri.line_to(ax - s6 * 0.6, ay + s6);
                                tri.line_to(ax + s6 * 0.8, ay);
                            }
                            tri.close();
                            c.fill_path(&tri, p.text_soft());
                        }
                        let gb =
                            Rect::new(row.x + 10.0 + indent, row.y + row.h * 0.5 - 8.0, 16.0, 16.0);
                        draw_glyph(
                            c,
                            p,
                            row_glyph(&it.kind, i),
                            Rect::new(gb.x + 1.0, gb.y + 1.0, 14.0, 14.0),
                            Look {
                                style: Style::default(),
                                hue: None,
                                mono: Some(if st.selected == Some(k) {
                                    p.accent_text()
                                } else {
                                    p.text_soft()
                                }),
                                depth: Depth::for_size(16.0).glyph_depth,
                            },
                        );
                        let tl = row.x + 10.0 + indent + 22.0;
                        let tr = if it.favoritable() {
                            row.right() - 30.0
                        } else {
                            row.right() - 8.0
                        };
                        draw_text(
                            c,
                            &f.bold,
                            &it.name,
                            Rect::new(tl, row.y + 3.0, (tr - tl).max(10.0), 16.0),
                            12.0,
                            Justify::Left,
                            p.text,
                        );
                        // a search result names the folders that hold it after its detail
                        let detail = if it.context.is_empty() {
                            it.detail.clone()
                        } else {
                            format!("{}  ·  {}", it.detail, it.context)
                        };
                        draw_text(
                            c,
                            &f.regular,
                            &detail,
                            Rect::new(tl, row.y + 19.0, (tr - tl).max(10.0), 14.0),
                            10.0,
                            Justify::Left,
                            p.text_dim,
                        );
                        if it.favoritable() {
                            let (cx, cy, h) = (row.right() - 18.0, row.y + row.h * 0.5, 14.0f32);
                            let pts: Vec<(f32, f32)> = (0..10)
                                .map(|k| {
                                    let r = if k % 2 == 0 { h * 0.5 } else { h * 0.2 };
                                    let a = -std::f32::consts::FRAC_PI_2
                                        + k as f32 * std::f32::consts::PI / 5.0;
                                    (cx + r * a.cos(), cy + r * a.sin())
                                })
                                .collect();
                            let mut path = Path::new();
                            push_poly(&mut path, &pts);
                            if it.favorite {
                                c.fill_path(&path, p.accent_text());
                            } else {
                                c.stroke_path(&path, 1.2, p.text_dim.with_alpha_f(0.7));
                            }
                        }
                    }
                    c.restore();
                    if !st.hint.is_empty() {
                        // a notice about the rows shown (a search that stopped early): under the list, never over a row
                        draw_text(
                            c,
                            &f.regular,
                            &st.hint,
                            Rect::new(lay.hint.x, lay.hint.y, lay.hint.w, lay.hint.h),
                            10.0,
                            Justify::Left,
                            p.text_dim,
                        );
                    }
                }
            }
        }
    }
    if matches!(st.open, Some(2) | Some(3)) {
        // Instruments / Effects: the card is the "Add to selected track" button (`PluginBrowserPage`)
        let ready = st
            .selected
            .and_then(|k| st.rows.get(k))
            .is_some_and(|r| matches!(r.kind.as_str(), "builtin" | "plugin"));
        let btn_r = lay.player.inflate(-8.0);
        crate::controls::draw_text_button(
            c,
            p,
            f,
            btn_r,
            "Add to selected track",
            false,
            p.accent,
            point_hovers(hover_pos, btn_r, ready),
            false,
            ready,
        );
    } else if !st.player.expanded {
        draw_player_compact(c, p, f, lay.player, &st.player);
    } else {
        draw_preview_player_ex(
            c,
            p,
            f,
            lay.player,
            &st.player.info(),
            st.player.progress,
            if st.player.volume > 0.0 {
                st.player.volume
            } else {
                0.8
            },
            Some(st.player.looping),
            (&st.player.peaks, &st.player.peaks_note),
        );
        draw_player_toggle(c, p, crate::browser::player_toggle(lay.player), true);
    }
    draw_collapse_arrow(c, p, area.x, area.y + area.h, false);
    if st.open.is_none() {
        draw_text(
            c,
            &f.regular,
            "Choose a category to browse.",
            Rect::new(lay.hint.x, lay.hint.y, lay.hint.w, 14.0),
            11.0,
            Justify::Centre,
            p.text_dim.with_alpha_f(0.8),
        );
    }
}

/// The compact Preview Player card: the file's name and the state with the time in the header, Play / Stop / Loop and
/// the volume slider on one row, and a thin progress line along the bottom edge. No waveform (that is the expanded card).
pub fn draw_player_compact(
    c: &mut Canvas,
    p: &Palette,
    f: &UiFonts,
    card: Rect,
    pl: &crate::browser::Player,
) {
    use crate::browser::{player_compact, PLAYER_STATUS_W, PLAYER_TOGGLE};
    c.fill_rounded_rect(card, radius::CONTROL, p.panel_sunken);
    c.stroke_rounded_rect(card, radius::CONTROL, 1.0, p.line());
    let r = player_compact(card);
    // header: the name (shortened when long), then the state and the time, clear of the toggle
    let status = pl.status();
    let status_x = r.header.right() - PLAYER_TOGGLE - 4.0 - PLAYER_STATUS_W;
    // long names and messages are shortened with "...", never run under the toggle or the status
    let title_w = (status_x - r.header.x - 6.0).max(20.0);
    let (title, th) = crate::lcd::fit(&f.bold, &pl.title(), title_w, 11.0);
    draw_text(
        c,
        &f.bold,
        &title,
        Rect::new(r.header.x, r.header.y, title_w, 16.0),
        th,
        Justify::Left,
        if pl.message.is_empty() {
            p.text
        } else {
            p.text_dim
        },
    );
    if !status.is_empty() {
        let (st, sh) = crate::lcd::fit(&f.regular, &status, PLAYER_STATUS_W, 10.0);
        draw_text(
            c,
            &f.regular,
            &st,
            Rect::new(status_x, r.header.y, PLAYER_STATUS_W, 16.0),
            sh,
            Justify::Right,
            p.text_dim,
        );
    }
    draw_player_toggle(c, p, crate::browser::player_toggle(card), false);
    // controls
    let cy = r.play.y + r.play.h * 0.5;
    for (rect, label) in [(r.play, "Play"), (r.stop, "Stop")] {
        crate::controls::draw_key(c, p, rect, false);
        draw_text(c, &f.regular, label, rect, 11.0, Justify::Centre, p.text);
    }
    crate::controls::draw_key(c, p, r.looping, pl.looping);
    draw_text(
        c,
        &f.regular,
        "Loop",
        r.looping,
        11.0,
        Justify::Centre,
        p.text,
    );
    // volume: the track starts 2 px inside the slider's rectangle; the thumb follows the same mapping as the click
    let vol = if pl.volume > 0.0 { pl.volume } else { 0.8 };
    let track = Rect::new(r.volume.x + 2.0, cy - 3.0, crate::sidebar::LOOP_SPAN, 6.0);
    let x = track.x + vol.clamp(0.0, 1.0) * track.w;
    crate::controls::draw_small_slider(c, p, track, x, 6.0);
    // progress along the bottom edge
    if pl.progress > 0.0 {
        c.fill_rect(
            Rect::new(
                card.x + 6.0,
                card.bottom() - 3.0,
                (card.w - 12.0) * pl.progress.clamp(0.0, 1.0),
                2.0,
            ),
            p.cyan(),
        );
    }
}

/// The expand / collapse chevron: points down when the card is expanded (press to collapse), up when compact.
pub fn draw_player_toggle(c: &mut Canvas, p: &Palette, r: Rect, expanded: bool) {
    let (cx, cy, s) = (r.x + r.w * 0.5, r.y + r.h * 0.5, 4.0f32);
    let mut path = Path::new();
    if expanded {
        path.move_to(cx - s, cy - s * 0.5);
        path.line_to(cx, cy + s * 0.5);
        path.line_to(cx + s, cy - s * 0.5);
    } else {
        path.move_to(cx - s, cy + s * 0.5);
        path.line_to(cx, cy - s * 0.5);
        path.line_to(cx + s, cy + s * 0.5);
    }
    c.stroke_path(&path, 1.6, p.text_dim.with_alpha_f(0.9));
}

/// Preview Player card (original `BrowserPanel::paint` / `resized`): 74 px sunken card, caption + info, progress bar,
/// Play / Stop buttons (as captured: slate fill, pale outline, 16 px text) and the preview-volume slider.
pub fn draw_preview_player(
    c: &mut Canvas,
    p: &Palette,
    f: &UiFonts,
    b: Rect,
    info: &str,
    progress: f32,
    volume: f32,
) {
    draw_preview_player_ex(c, p, f, b, info, progress, volume, None, (&[], ""));
}

/// The card with a Loop toggle between Stop and the volume slider (`Some(on)`); `None` is the card without it.
pub fn draw_preview_player_ex(
    c: &mut Canvas,
    p: &Palette,
    f: &UiFonts,
    b: Rect,
    info: &str,
    progress: f32,
    volume: f32,
    looping: Option<bool>,
    wave: (&[(f32, f32)], &str),
) {
    c.fill_rounded_rect(b, radius::CONTROL, p.panel_sunken);
    c.stroke_rounded_rect(b, radius::CONTROL, 1.0, p.line());
    let pb = Rect::new(b.x + 8.0, b.y + 4.0, b.w - 16.0, b.h - 8.0);
    draw_text(
        c,
        &f.bold,
        "PREVIEW PLAYER",
        Rect::new(pb.x, pb.y, 92.0, 16.0),
        10.3,
        Justify::Left,
        p.text_dim,
    );
    // the expanded card has the toggle at the header's right end; the caption stops short of it
    let info_w = pb.w
        - 92.0
        - if looping.is_some() {
            crate::browser::PLAYER_TOGGLE + 4.0
        } else {
            0.0
        };
    let (info_s, info_h) = if looping.is_some() {
        crate::lcd::fit(&f.regular, info, info_w, 10.5)
    } else {
        (info.to_string(), 10.5)
    };
    draw_text(
        c,
        &f.regular,
        &info_s,
        Rect::new(pb.x + 92.0, pb.y, info_w, 16.0),
        info_h,
        Justify::Right,
        p.text,
    );
    let (by, bh);
    if looping.is_some() {
        // waveform strip: the real peaks of the file, the played part brighter, a playhead at the position
        let strip = Rect::new(
            pb.x,
            pb.y + crate::browser::WAVE_TOP,
            pb.w,
            crate::browser::WAVE_H,
        );
        c.fill_rounded_rect(strip, radius::SMALL, p.panel);
        let (peaks, note) = wave;
        let mid = strip.y + strip.h * 0.5;
        if peaks.is_empty() {
            if !note.is_empty() {
                draw_text(
                    c,
                    &f.regular,
                    note,
                    strip,
                    10.0,
                    Justify::Centre,
                    p.text_dim,
                );
            }
        } else {
            let cols = strip.w.floor().max(1.0) as usize;
            let played = progress.clamp(0.0, 1.0);
            for i in 0..cols {
                let a = i * peaks.len() / cols;
                let z = ((i + 1) * peaks.len() / cols).clamp(a + 1, peaks.len());
                let (mut lo, mut hi) = (0.0f32, 0.0f32);
                for &(l, hh) in &peaks[a..z] {
                    lo = lo.min(l);
                    hi = hi.max(hh);
                }
                let half = strip.h * 0.5 - 1.0;
                let top = mid - hi.clamp(0.0, 1.0) * half;
                let bot = mid - lo.clamp(-1.0, 0.0) * half;
                let col = if (i as f32 / cols as f32) < played {
                    p.accent
                } else {
                    p.text_dim.with_alpha_f(0.7)
                };
                c.fill_rect(
                    Rect::new(strip.x + i as f32, top, 1.0, (bot - top).max(1.0)),
                    col,
                );
            }
        }
        if progress > 0.0 {
            let x = strip.x + strip.w * progress.min(1.0);
            c.fill_rect(Rect::new(x - 0.5, strip.y, 1.0, strip.h), p.cyan());
        }
        by = pb.y + crate::browser::WAVE_TOP + crate::browser::WAVE_H + 4.0;
        bh = pb.y + pb.h - by;
    } else {
        let prog = Rect::new(pb.x, pb.y + 18.0, pb.w, 6.0);
        c.fill_rounded_rect(prog, radius::for_rect(prog), p.panel_raised);
        if progress > 0.0 {
            c.fill_rounded_rect(
                Rect::new(prog.x, prog.y, prog.w * progress.min(1.0), prog.h),
                radius::SMALL,
                p.cyan(),
            );
        }
        by = prog.y + 6.0 + 5.0;
        bh = pb.y + pb.h - by;
    }
    for (x, w, label) in [(pb.x, 64.0, "Play"), (pb.x + 70.0, 54.0, "Stop")] {
        let r = Rect::new(x, by, w, bh);
        crate::controls::draw_key(c, p, r, false);
        draw_text(c, &f.regular, label, r, 16.0, Justify::Centre, p.text);
    }
    // volume slider: 6 px track, 12 px thumb
    let mut sx = pb.x + 70.0 + 54.0 + 8.0;
    let mut span = 94.0;
    if let Some(on) = looping {
        let r = Rect::new(pb.x + 130.0, by, 44.0, bh);
        crate::controls::draw_key(c, p, r, on);
        draw_text(c, &f.regular, "Loop", r, 12.0, Justify::Centre, p.text);
        sx = pb.x + LOOP_SLIDER_X;
        span = LOOP_SPAN;
    }
    let cy = by + bh * 0.5;
    let track = Rect::new(sx + 10.0, cy - 3.0, span, 6.0);
    let tx = sx + 8.0 + volume.clamp(0.0, 1.0) * span;
    crate::controls::draw_small_slider(c, p, track, tx, 6.0);
}

/// Collapse chevron at the bottom-left of the side area (drawn in the rail column).
pub fn draw_collapse_arrow(c: &mut Canvas, p: &Palette, x: f32, bottom: f32, collapsed: bool) {
    let cy = bottom - 22.5;
    let cx = x + 22.0;
    let col = p.text_dim;
    // collapsed: the chevron points right (expand), otherwise left (collapse)
    let d = if collapsed { -1.0 } else { 1.0 };
    c.draw_line(
        Point::new(cx + 4.7 * d, cy - 7.4),
        Point::new(cx - 4.7 * d, cy),
        2.5,
        col,
    );
    c.draw_line(
        Point::new(cx - 4.7 * d, cy),
        Point::new(cx + 4.7 * d, cy + 7.4),
        2.5,
        col,
    );
}
