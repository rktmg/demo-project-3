//! Samples: the list with its search, views and categories, the chosen sample, and the sample folders.

use super::ctl::{Ctl, CtlLook};
use super::kit::{Kit, GAP, PAD, STRIP, T_BODY, T_CAPTION, T_SMALL, T_TITLE};
use super::surface::{body_top, column, size};
use super::*;
use crate::lcd::Justify;
use crate::palette::space;
use yamaar_gfx::Rect;

const SIDE_W: f32 = 300.0;
const ROW_H: f32 = 28.0;
/// From the card's top to the first row: the field, the categories (two lines) and the column heads.
const LIST_TOP: f32 = STRIP + 134.0;

fn card() -> Rect {
    let (x, w) = column();
    let h = LIST_TOP + sample_rows_visible() as f32 * ROW_H + 8.0;
    Rect::new(x, body_top(), w - SIDE_W - GAP, h)
}
fn chosen_card() -> Rect {
    let c = card();
    Rect::new(c.right() + GAP, c.y, SIDE_W, 272.0)
}
fn folders_card() -> Rect {
    let c = chosen_card();
    Rect::new(
        c.x,
        c.bottom() + GAP,
        SIDE_W,
        (card().bottom() - c.bottom() - GAP).max(210.0),
    )
}

/// Sample rows the list shows at once, for the height of the window; the rest is reached by scrolling.
pub fn sample_rows_visible() -> usize {
    ((size().1 - body_top() - LIST_TOP - 22.0) / ROW_H)
        .floor()
        .max(8.0) as usize
}

fn row_rect(i: usize) -> Rect {
    let c = card();
    Rect::new(
        c.x + space::S,
        c.y + LIST_TOP + i as f32 * ROW_H,
        c.w - 28.0,
        ROW_H - 2.0,
    )
}

fn first_row(st: &DashboardState, len: usize) -> usize {
    st.sample_scroll
        .min(len.saturating_sub(sample_rows_visible()))
}

pub(crate) fn controls(st: &DashboardState) -> Vec<Ctl> {
    use CtlLook as L;
    use DashAction as A;
    let c = card();
    let (x, w) = (c.x + PAD, c.w - 2.0 * PAD);
    let top = c.y + STRIP + 12.0;
    let views_w = 272.0;
    let mut v = vec![Ctl::new(
        st.sample_search.clone(),
        A::FocusSampleSearch,
        Rect::new(x, top, w - views_w - space::M, 30.0),
        L::Field("Search samples...", Some(Glyph::Search)),
    )
    .on(st.sample_search_focus)];
    let widths = [48.0, 88.0, 124.0];
    let mut vx = x + w - views_w;
    for (i, name) in SAMPLE_VIEWS.iter().enumerate() {
        let r = Rect::new(vx, top, widths[i], 30.0);
        vx += widths[i] + 6.0;
        let step = i as i32 - st.sample_view as i32;
        v.push(Ctl::new(*name, A::SampleView(step), r, L::Button).on(i == st.sample_view));
    }
    // six categories in a line, the first one ("All categories") wider
    for (i, name) in SAMPLE_CATEGORIES.iter().enumerate() {
        let pitch = (w + 6.0) / 6.0;
        let r = Rect::new(
            x + (i % 6) as f32 * pitch,
            top + 38.0 + (i / 6) as f32 * 30.0,
            pitch - 6.0,
            24.0,
        );
        let step = i as i32 - st.sample_category as i32;
        v.push(Ctl::new(*name, A::SampleCategory(step), r, L::Button).on(i == st.sample_category));
    }
    let b = chosen_card();
    let (bx, bw) = (b.x + PAD, b.w - 2.0 * PAD);
    let half = (bw - 8.0) * 0.5;
    let sel = st.sample_selected.and_then(|i| st.samples.get(i));
    let has = sel.is_some();
    let fav = sel.is_some_and(|s| st.favorite_samples.contains(&s.key));
    let y = b.y + 150.0;
    v.push(
        Ctl::new(
            "Play",
            A::PlaySample,
            Rect::new(bx, y, half, 28.0),
            L::Button,
        )
        .enabled(has),
    );
    v.push(Ctl::new(
        "Stop",
        A::StopSample,
        Rect::new(bx + half + 8.0, y, half, 28.0),
        L::Button,
    ));
    v.push(
        Ctl::new(
            if fav { "Unfavourite" } else { "Favourite" },
            A::ToggleFavoriteSample(st.sample_selected.unwrap_or(usize::MAX)),
            Rect::new(bx, y + 34.0, half, 28.0),
            L::Button,
        )
        .on(fav)
        .enabled(has),
    );
    v.push(
        Ctl::new(
            "Show file",
            A::ShowSampleFile,
            Rect::new(bx + half + 8.0, y + 34.0, half, 28.0),
            L::Button,
        )
        .enabled(has),
    );
    v.push(
        Ctl::new(
            "Add to Beat Station",
            A::AddSampleToBeat,
            Rect::new(bx, y + 74.0, bw, 32.0),
            L::Primary,
        )
        .enabled(has),
    );
    let d = folders_card();
    let y = d.bottom() - 74.0;
    v.push(Ctl::new(
        "Add folder",
        A::AddSampleFolder,
        Rect::new(bx, y, half, 28.0),
        L::Button,
    ));
    v.push(Ctl::new(
        "Remove last folder",
        A::RemoveSampleFolder,
        Rect::new(bx + half + 8.0, y, half, 28.0),
        L::Button,
    ));
    v.push(Ctl::new(
        "Rescan",
        A::RescanSamples,
        Rect::new(bx, y + 34.0, half, 28.0),
        L::Button,
    ));
    v.push(Ctl::new(
        "Open in Browser",
        A::OpenSamples,
        Rect::new(bx + half + 8.0, y + 34.0, half, 28.0),
        L::Button,
    ));
    let rows = sample_rows(st);
    let first = first_row(st, rows.len());
    for (j, &abs) in rows
        .iter()
        .skip(first)
        .take(sample_rows_visible())
        .enumerate()
    {
        let r = row_rect(j);
        let s = &st.samples[abs];
        let star = Rect::new(r.right() - 32.0, r.y, 32.0, r.h);
        v.push(
            Ctl::new("Favourite", A::ToggleFavoriteSample(abs), star, L::Star)
                .on(st.favorite_samples.contains(&s.key)),
        );
        v.push(
            Ctl::new(s.name.clone(), A::SelectSample(abs), r, L::Own)
                .on(st.sample_selected == Some(abs)),
        );
    }
    v
}

pub(crate) fn bottom() -> f32 {
    card().bottom().max(folders_card().bottom())
}

pub(crate) fn draw(k: &mut Kit, st: &DashboardState) {
    let c = card();
    k.card(c);
    k.title(c, "Sample library");
    list(k, st, c);
    chosen(k, st);
    folders(k, st);
}

fn list(k: &mut Kit, st: &DashboardState, c: Rect) {
    let rows = sample_rows(st);
    let first = first_row(st, rows.len());
    let visible = sample_rows_visible();
    let r0 = row_rect(0);
    // the list lies in the panel, under a head of its own
    let line = |y: f32| Rect::new(c.x + 1.0, y, c.w - 2.0, 1.0);
    k.c.fill_rect(line(c.y + LIST_TOP - 26.0), k.p.line());
    k.c.fill_rect(line(c.y + LIST_TOP - 2.0), k.p.line());
    // name, category, folder, size
    let col = |t: f32| r0.x + 34.0 + t * (r0.w - 70.0);
    let cols = [col(0.0), col(0.46), col(0.66), col(0.88)];
    if rows.is_empty() {
        let (title, text) = if st.samples.is_empty() {
            (
                "Bring your sounds",
                "Add a folder of samples with \"Add folder\". Everything in it can be searched, played and added to the Beat Station here.",
            )
        } else if st.sample_view == 1 {
            (
                "No favourites here yet",
                "Click the star of a sample to keep it at hand.",
            )
        } else if st.sample_view == 2 {
            (
                "Nothing used yet",
                "Samples you play or add show up here, the latest first.",
            )
        } else {
            ("No samples match", "Try another word or another category.")
        };
        let (x, y, w) = (c.x + PAD, c.y + LIST_TOP + 14.0, c.w - 2.0 * PAD);
        k.left(true, title, x, y, w, T_TITLE, k.p.text);
        let area = Rect::new(x, y + 24.0, w.min(560.0), 60.0);
        k.para(text, area, T_BODY, 3, k.p.text_dim);
        return;
    }
    for (x, t) in cols.iter().zip(["Sample", "Category", "Folder", "Size"]) {
        let at = Rect::new(*x, c.y + LIST_TOP - 25.0, 120.0, 23.0);
        k.text(true, t, at, T_CAPTION, Justify::Left, k.p.text_dim);
    }
    for (j, &abs) in rows.iter().skip(first).take(visible).enumerate() {
        let r = row_rect(j);
        let s = &st.samples[abs];
        let on = st.sample_selected == Some(abs);
        k.row_wash(r, on);
        let ink = if on || k.over(r) {
            k.p.accent
        } else {
            k.p.text_dim
        };
        let g = Rect::new(r.x + 11.0, r.y + (r.h - 11.0) * 0.5, 11.0, 11.0);
        k.glyph(Glyph::Play, g, ink);
        let cells = [
            (cols[0], cols[1], s.name.clone()),
            (cols[1], cols[2], s.category.clone()),
            (cols[2], cols[3], s.folder.clone()),
            (cols[3], r.right() - 22.0, size_text(s.size)),
        ];
        for (n, (x, end, t)) in cells.into_iter().enumerate() {
            let (size, col) = if n == 0 {
                (T_BODY, k.p.text)
            } else {
                (T_SMALL, k.p.text_dim)
            };
            let at = Rect::new(x, r.y, end - x - space::M, r.h);
            k.text(n == 0 && on, &t, at, size, Justify::Left, col);
        }
    }
    let track = Rect::new(
        c.right() - 11.0,
        c.y + LIST_TOP + 2.0,
        8.0,
        visible as f32 * ROW_H - 4.0,
    );
    k.scrollbar(track, first as f32, visible as f32, rows.len() as f32);
}

fn chosen(k: &mut Kit, st: &DashboardState) {
    let r = chosen_card();
    let sel = st.sample_selected.and_then(|i| st.samples.get(i));
    k.card(r);
    k.title(r, "Selected sample");
    let (x, w) = (r.x + PAD, r.w - 2.0 * PAD);
    match sel {
        Some(e) => {
            k.left(true, &e.name, x, r.y + 41.0, w, T_TITLE, k.p.text);
            let tw = k.tag(x, r.y + 65.0, &e.category, k.p.text);
            let facts = size_text(e.size);
            let at = Rect::new(x + tw + 10.0, r.y + 65.0, w - tw - 10.0, 18.0);
            k.text(false, &facts, at, T_SMALL, Justify::Left, k.p.text_dim);
            let info = match st.sample_info {
                Some((rate, ch, secs)) => {
                    let ch = match ch {
                        1 => "mono".to_string(),
                        2 => "stereo".to_string(),
                        n => format!("{n} channels"),
                    };
                    format!("{secs:.2} s  ·  {rate:.0} Hz  ·  {ch}")
                }
                None => "Its length and format could not be read.".into(),
            };
            k.left(false, &info, x, r.y + 91.0, w, T_SMALL, k.p.text_dim);
        }
        None => {
            let t = "Click a sample in the list to hear it and to see it here.";
            let at = Rect::new(x, r.y + 41.0, w, 60.0);
            k.para(t, at, T_BODY, 3, k.p.text_dim);
        }
    }
    k.left(
        true,
        &st.sample_status,
        x,
        r.y + 116.0,
        w,
        T_SMALL,
        k.p.accent,
    );
}

fn folders(k: &mut Kit, st: &DashboardState) {
    let r = folders_card();
    k.card(r);
    k.title(r, "Sample folders");
    let (x, w) = (r.x + PAD, r.w - 2.0 * PAD);
    let top = r.y + 41.0;
    if st.sample_folders.is_empty() {
        let t = "No sample folders yet. Add one with Add folder.";
        let at = Rect::new(x, top, w, 60.0);
        k.para(t, at, T_BODY, 3, k.p.text_dim);
        return;
    }
    let room = (((r.h - 41.0 - 82.0) / 22.0) as usize).max(1);
    let n = st.sample_folders.len();
    let shown = if n > room { room - 1 } else { n };
    for (i, f) in st.sample_folders.iter().take(shown).enumerate() {
        let y = top + i as f32 * 22.0;
        let hue = k.p.accent_text();
        k.glyph(Glyph::Folder, Rect::new(x, y + 2.0, 14.0, 14.0), hue);
        // the end of a path says which folder it is
        let mut t = f.clone();
        while k.width(false, &t, T_SMALL) > w - 24.0 && t.chars().count() > 4 {
            t = format!(
                "...{}",
                t.trim_start_matches("...")
                    .chars()
                    .skip(1)
                    .collect::<String>()
            );
        }
        k.left(false, &t, x + 22.0, y, w - 20.0, T_SMALL, k.p.text);
    }
    if n > shown {
        let t = format!("and {} more", n - shown);
        let y = top + shown as f32 * 22.0;
        k.left(false, &t, x + 22.0, y, w, T_SMALL, k.p.text_dim);
    }
}
