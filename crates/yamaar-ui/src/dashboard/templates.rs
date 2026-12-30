//! Project Templates: each template as a card with a picture of what it really makes (read from the project it builds), and
//! beside them the settings of the new project.

use super::ctl::{Ctl, CtlLook};
use super::kit::{Kit, GAP, PAD, T_BODY, T_CAPTION, T_SMALL, T_TITLE};
use super::surface::{body_top, cell, column};
use super::*;
use crate::lcd::Justify;
use yamaar_gfx::Rect;

const PANEL_W: f32 = 322.0;
const PANEL_H: f32 = 540.0;
const CARD_H: f32 = 232.0;

fn area() -> (f32, f32) {
    let (x, w) = column();
    (x, w - PANEL_W - GAP)
}
fn card_rect(i: usize) -> Rect {
    let a = area();
    let n = ((a.1 + GAP) / (226.0 + GAP)).floor().clamp(1.0, 4.0) as usize;
    cell(a, n, GAP, body_top(), CARD_H, i)
}
fn panel() -> Rect {
    let (x, w) = column();
    Rect::new(x + w - PANEL_W, body_top(), PANEL_W, PANEL_H)
}

fn total(st: &DashboardState) -> usize {
    TEMPLATES.len() + st.custom_templates.len()
}
fn chosen(st: &DashboardState) -> usize {
    st.template_selected.min(total(st) - 1)
}
fn name_of(st: &DashboardState, i: usize) -> &str {
    match TEMPLATES.get(i) {
        Some(t) => t.0,
        None => st
            .custom_templates
            .get(i - TEMPLATES.len())
            .map_or("", |t| t.0.as_str()),
    }
}
/// What template `i` makes.
pub(crate) fn preview_of(st: &DashboardState, i: usize) -> Option<&ProjectSummary> {
    if i < TEMPLATES.len() {
        return st.template_previews.get(i);
    }
    let (_, path) = st.custom_templates.get(i - TEMPLATES.len())?;
    st.summaries.get(path)
}

pub(crate) fn controls(st: &DashboardState) -> Vec<Ctl> {
    use CtlLook as L;
    use DashAction as A;
    let mut v = Vec::new();
    // the quick way: a click creates the project at once, with the template's own settings
    for i in 0..TEMPLATES.len() {
        let r = card_rect(i);
        let b = Rect::new(r.right() - 80.0, r.bottom() - 36.0, 70.0, 26.0);
        v.push(Ctl::new("Create", A::Template(i), b, L::Button));
    }
    let p = panel();
    let (x, w) = (p.x + PAD, p.w - 2.0 * PAD);
    v.push(
        Ctl::new(
            st.template_name.clone(),
            A::FocusTemplateName,
            Rect::new(x, p.y + 82.0, w, 30.0),
            L::Field("Untitled", None),
        )
        .on(st.template_name_focus),
    );
    let bw = 44.0;
    for (k, (d, label)) in [(-10, "-10"), (-1, "-"), (1, "+"), (10, "+10")]
        .into_iter()
        .enumerate()
    {
        let bx = if k < 2 {
            x + k as f32 * (bw + 6.0)
        } else {
            x + w - (4 - k) as f32 * (bw + 6.0) + 6.0
        };
        v.push(Ctl::new(
            label,
            A::TemplateBpm(d),
            Rect::new(bx, p.y + 138.0, bw, 30.0),
            L::Button,
        ));
    }
    for (i, (n, d)) in TIME_SIGNATURES.iter().enumerate() {
        let r = cell((x, w), 4, 6.0, p.y + 194.0, 26.0, i);
        let step = i as i32 - st.template_sig as i32;
        v.push(
            Ctl::new(format!("{n}/{d}"), A::TemplateSignature(step), r, L::Button)
                .on(i == st.template_sig),
        );
    }
    for (i, name) in KEY_NAMES.iter().enumerate() {
        // "No key" takes two places of the grid of seven
        let r = if i == 0 {
            let c = cell((x, w), 7, 5.0, p.y + 278.0, 26.0, 0);
            Rect::new(c.x, c.y, c.w * 2.0 + 5.0, c.h)
        } else {
            cell((x, w), 7, 5.0, p.y + 278.0, 26.0, i + 1)
        };
        let step = i as i32 - st.template_key as i32;
        v.push(Ctl::new(*name, A::TemplateKey(step), r, L::Button).on(i == st.template_key));
    }
    let key = st.template_key > 0;
    for (d, label, bx) in [(-1, "<", x), (1, ">", x + w - 34.0)] {
        v.push(
            Ctl::new(
                label,
                A::TemplateScale(d),
                Rect::new(bx, p.y + 344.0, 34.0, 26.0),
                L::Button,
            )
            .enabled(key),
        );
    }
    v.push(
        Ctl::new(
            "Metronome",
            A::TemplateMetronome,
            Rect::new(x - 2.0, p.y + 382.0, w, 28.0),
            L::Toggle,
        )
        .on(st.template_metronome),
    );
    v.push(Ctl::new(
        "Create project",
        A::CreateFromTemplate,
        Rect::new(x, p.y + 424.0, w, 34.0),
        L::Primary,
    ));
    v.push(Ctl::new(
        "Save open project as template",
        A::SaveCustomTemplate,
        Rect::new(x, p.y + 494.0, w, 30.0),
        L::Button,
    ));
    for k in 0..st.custom_templates.len() {
        let r = card_rect(TEMPLATES.len() + k);
        let y = r.bottom() - 36.0;
        if st.template_delete_pending == Some(k) {
            v.push(Ctl::new(
                "Yes, delete it",
                A::ConfirmDeleteTemplate,
                Rect::new(r.x + 10.0, y, 112.0, 26.0),
                L::Primary,
            ));
            v.push(Ctl::new(
                "Keep it",
                A::CancelDeleteTemplate,
                Rect::new(r.x + 130.0, y, 76.0, 26.0),
                L::Button,
            ));
        } else {
            v.push(Ctl::new(
                "Delete",
                A::DeleteCustomTemplate(k),
                Rect::new(r.right() - 80.0, y, 70.0, 26.0),
                L::Button,
            ));
        }
    }
    // the cards themselves, under their buttons
    for i in 0..total(st) {
        v.push(
            Ctl::new(name_of(st, i), A::SelectTemplate(i), card_rect(i), L::Own)
                .on(i == chosen(st)),
        );
    }
    v
}

pub(crate) fn bottom(st: &DashboardState) -> f32 {
    card_rect(total(st) - 1).bottom().max(panel().bottom())
}

pub(crate) fn draw(k: &mut Kit, st: &DashboardState) {
    for i in 0..total(st) {
        card(k, st, i);
    }
    let p = panel();
    k.card(p);
    k.title(p, "New project");
    let (x, w) = (p.x + PAD, p.w - 2.0 * PAD);
    let from = format!("from \"{}\"", name_of(st, chosen(st)));
    k.left(false, &from, x, p.y + 38.0, w, T_SMALL, k.p.text_dim);
    let caption = |k: &mut Kit, t: &str, y: f32| {
        k.left(true, t, x, p.y + y, w, T_SMALL, k.p.text_dim);
    };
    caption(k, "Name", 62.0);
    caption(k, "Tempo", 118.0);
    let bpm = format!("{} BPM", st.template_bpm);
    k.text(
        true,
        &bpm,
        Rect::new(x + 96.0, p.y + 138.0, w - 192.0, 30.0),
        T_TITLE,
        Justify::Centre,
        k.p.text,
    );
    caption(k, "Time signature", 174.0);
    caption(k, "Key", 258.0);
    let scale = yamaar_midi::scales::ALL_SCALES[st.template_scale.min(KEY_SCALES - 1)];
    let col =
        k.p.text
            .with_alpha_f(if st.template_key > 0 { 1.0 } else { 0.4 });
    k.text(
        true,
        yamaar_midi::scales::scale_name(scale),
        Rect::new(x + 38.0, p.y + 344.0, w - 76.0, 26.0),
        T_BODY,
        Justify::Centre,
        col,
    );
    let hint = "Replaces the open project; asks about unsaved changes.";
    k.para(
        hint,
        Rect::new(x, p.y + 463.0, w, 32.0),
        T_CAPTION,
        2,
        k.p.text_dim,
    );
}

fn card(k: &mut Kit, st: &DashboardState, i: usize) {
    let r = card_rect(i);
    let custom = i >= TEMPLATES.len();
    let on = i == chosen(st);
    let name = name_of(st, i).to_string();
    let sum = preview_of(st, i);
    k.strip_card(r, kit::project_colour(&name), on);
    let cover = Rect::new(r.x + 8.0, r.y + 10.0, r.w - 16.0, 92.0);
    k.cover(cover, sum);
    let (x, w) = (r.x + 10.0, r.w - 20.0);
    k.left(true, &name, x, cover.bottom() + 7.0, w, T_TITLE, k.p.text);
    let what = match TEMPLATES.get(i) {
        Some(t) => t.1.to_string(),
        None => "Your own template, saved from a project.".to_string(),
    };
    let contents = sum.map_or_else(String::new, ProjectSummary::contents);
    let text = Rect::new(x, cover.bottom() + 29.0, w, 60.0);
    let lines = if custom { 1 } else { 3 };
    let y = k.para(&what, text, T_SMALL, lines, k.p.text_dim);
    if custom && !contents.is_empty() {
        k.para(
            &contents,
            Rect::new(x, y + 2.0, w, 36.0),
            T_SMALL,
            2,
            k.p.text,
        );
    }
    if st.template_delete_pending == Some(i.wrapping_sub(TEMPLATES.len())) && custom {
        return;
    }
    let tag = if custom {
        "CUSTOM TEMPLATE".to_string()
    } else {
        sum.map_or_else(String::new, |s| format!("{} BPM", s.bpm_text()))
    };
    if !tag.is_empty() {
        let col = if custom { k.p.accent } else { k.p.text_dim };
        k.tag(x, r.bottom() - 32.0, &tag, col);
    }
}
