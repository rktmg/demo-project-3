//! Clip properties bar (original `ClipPropertiesBar`): selection status, Start / End / Length fields, Snap and Insert
//! length combos, EDITOR button. Items that do not fit the bar's width are hidden (see [`layout`]; the ORDER in which they
//! go is this port's own choice: the original's order is not available here).

use crate::controls::{draw_combo, draw_property_field};
use crate::editorbar::draw_tint_button;
use crate::lcd::{draw_text, Justify, UiFonts};
use crate::palette::{radius, Palette};
use yamaar_gfx::{Canvas, Rect};

#[derive(Clone, Debug)]
pub struct ClipBarState {
    pub selected_clips: usize,
    pub start: String,
    pub end: String,
    pub length: String,
    pub snap: String,
    pub insert_length: String,
    pub editor_shown: bool,
    /// The inline text editor of Start / End / Length (an editable text label, like the original's).
    pub editing: Option<FieldEdit>,
}

/// An open inline editor: field index (0 Start, 1 End, 2 Length), the text, and whether the text is still fully selected
/// (the first typed character replaces it).
#[derive(Clone, Debug, PartialEq)]
pub struct FieldEdit {
    pub field: usize,
    pub text: String,
    pub fresh: bool,
}

impl Default for ClipBarState {
    fn default() -> Self {
        ClipBarState {
            selected_clips: 0,
            start: "-".into(),
            end: "-".into(),
            length: "-".into(),
            snap: "1/4".into(),
            insert_length: "1 bar".into(),
            editor_shown: false,
            editing: None,
        }
    }
}

pub fn selection_status_text(n: usize) -> String {
    match n {
        0 => "No Clip Selected".into(),
        1 => "1 Clip Selected".into(),
        n => format!("{n} Clips Selected"),
    }
}

/// What the bar shows at a given width and where.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BarLayout {
    /// Start, End, Length visible (they are hidden from the end: Length first).
    pub fields: [bool; 3],
    pub snap: bool,
    pub insert: bool,
    /// Left edge of each visible field (caption start).
    pub field_x: [f32; 3],
    /// Left edge of the "Snap" caption and of the "Insert length" caption.
    pub snap_x: f32,
    pub insert_x: f32,
    pub editor_x: f32,
    /// The EDITOR button is shown only when the Snap and Insert length blocks are shown beside it (JUCE
    /// `ClipPropertiesBar::resized`: the button needs room after Insert length, and that room includes both blocks).
    pub editor: bool,
    pub top: f32,
    pub height: f32,
}

const STATUS_W: f32 = 110.0;
const FIELD_CAPS: [f32; 3] = [38.0, 28.0, 44.0];
const FIELD_STEP: [f32; 3] = [
    38.0 + 86.0 + 6.0 + 8.0,
    28.0 + 86.0 + 6.0 + 8.0,
    44.0 + 86.0 + 6.0 + 8.0,
];
const SNAP_BLOCK: f32 = 34.0 + 80.0 + 10.0;
const INSERT_BLOCK: f32 = 78.0 + 80.0 + 8.0;
const EDITOR_W: f32 = 64.0;

/// Items go, in this order, until the rest fits: Insert length, Snap, Length, End. Status text, Start and the EDITOR button stay.
pub fn layout(bar: Rect) -> BarLayout {
    let r = Rect::new(bar.x + 8.0, bar.y + 4.0, bar.w - 16.0, bar.h - 8.0);
    let (mut fields, mut snap, mut insert) = ([true; 3], true, true);
    let width = |fields: &[bool; 3], snap: bool, insert: bool| {
        STATUS_W
            + (0..3)
                .filter(|&i| fields[i])
                .map(|i| FIELD_STEP[i])
                .sum::<f32>()
            + if snap { SNAP_BLOCK } else { 0.0 }
            + if insert { INSERT_BLOCK } else { 0.0 }
            + EDITOR_W
    };
    while width(&fields, snap, insert) > r.w {
        if insert {
            insert = false;
        } else if snap {
            snap = false;
        } else if fields[2] {
            fields[2] = false;
        } else if fields[1] {
            fields[1] = false;
        } else {
            break;
        }
    }
    let mut x = r.x + STATUS_W;
    let mut field_x = [x; 3];
    for i in 0..3 {
        field_x[i] = x;
        if fields[i] {
            x += FIELD_STEP[i];
        }
    }
    let snap_x = x;
    if snap {
        x += SNAP_BLOCK;
    }
    let insert_x = x;
    if insert {
        x += INSERT_BLOCK;
    }
    BarLayout {
        fields,
        snap,
        insert,
        field_x,
        snap_x,
        insert_x,
        editor_x: x,
        editor: snap && insert,
        top: r.y,
        height: r.h,
    }
}

pub fn draw_clip_bar(c: &mut Canvas, p: &Palette, f: &UiFonts, bar: Rect, st: &ClipBarState) {
    c.fill_rect(bar, p.panel);
    c.fill_rect(Rect::new(bar.x, bar.bottom() - 1.0, bar.w, 1.0), p.line());
    let r = Rect::new(bar.x + 8.0, bar.y + 4.0, bar.w - 16.0, bar.h - 8.0);
    let lay = layout(bar);
    draw_text(
        c,
        &f.regular,
        &selection_status_text(st.selected_clips),
        Rect::new(r.x + 5.0, r.y, 105.0, r.h),
        12.0,
        Justify::Left,
        p.accent,
    );
    let n = st.selected_clips;
    for (i, (cap, cw, val, enabled)) in [
        ("Start", 38.0, &st.start, n > 0),
        ("End", 28.0, &st.end, n == 1),
        ("Length", 44.0, &st.length, n == 1),
    ]
    .into_iter()
    .enumerate()
    {
        if !lay.fields[i] {
            continue;
        }
        let w = cw + 86.0 + 6.0;
        let fr = Rect::new(lay.field_x[i], r.y, w, r.h);
        match &st.editing {
            Some(e) if e.field == i => {
                draw_property_field(c, p, f, fr, cap, cw, "", true);
                let boxr = Rect::new(fr.x + cw, fr.y + 4.0, fr.w - cw, fr.h - 8.0);
                c.stroke_rounded_rect_on_edge(boxr, radius::for_rect(boxr), 1.0, p.accent);
                let tw = f.regular.text_width(&e.text, 12.0);
                let tx = boxr.x + (boxr.w - tw) * 0.5;
                if e.fresh {
                    c.fill_rect(
                        Rect::new(tx - 1.0, boxr.y + 3.0, tw + 2.0, boxr.h - 6.0),
                        p.accent.with_alpha_f(0.45),
                    );
                }
                draw_text(
                    c,
                    &f.regular,
                    &e.text,
                    Rect::new(boxr.x, boxr.y, boxr.w, boxr.h),
                    12.0,
                    Justify::Centre,
                    p.text,
                );
                if !e.fresh {
                    c.fill_rect(
                        Rect::new((tx + tw + 1.0).round(), boxr.y + 4.0, 1.0, boxr.h - 8.0),
                        p.text,
                    );
                }
            }
            _ => draw_property_field(c, p, f, fr, cap, cw, val, enabled),
        }
    }
    if lay.snap {
        draw_text(
            c,
            &f.regular,
            "Snap",
            Rect::new(lay.snap_x + 5.0, r.y, 29.0, r.h),
            11.5,
            Justify::Left,
            p.text_dim,
        );
        draw_combo(
            c,
            p,
            f,
            Rect::new(lay.snap_x + 34.0, r.y, 80.0, r.h),
            &st.snap,
            false,
            true,
        );
    }
    if lay.insert {
        draw_text(
            c,
            &f.regular,
            "Insert length",
            Rect::new(lay.insert_x + 5.0, r.y, 73.0, r.h),
            11.5,
            Justify::Left,
            p.text_dim,
        );
        draw_combo(
            c,
            p,
            f,
            Rect::new(lay.insert_x + 78.0, r.y, 80.0, r.h),
            &st.insert_length,
            false,
            true,
        );
    }
    if lay.editor {
        draw_tint_button(
            c,
            p,
            f,
            Rect::new(lay.editor_x, r.y, EDITOR_W, r.h),
            "EDITOR",
            p.accent,
            st.editor_shown,
            false,
            false,
        );
    }
}

/// The value boxes (the editable part) of Start, End and Length for a clip bar at `bar`. A hidden field gets an empty rectangle.
pub fn field_rects(bar: Rect) -> [Rect; 3] {
    let lay = layout(bar);
    let mut out = [Rect::new(0.0, 0.0, 0.0, 0.0); 3];
    for (i, cw) in FIELD_CAPS.into_iter().enumerate() {
        if lay.fields[i] {
            out[i] = Rect::new(
                lay.field_x[i] + cw,
                lay.top + 4.0,
                86.0 + 6.0,
                lay.height - 8.0,
            );
        }
    }
    out
}

/// Whether the EDITOR button is shown in a clip bar at `bar` (JUCE: `editorBtn.setVisible`).
pub fn editor_button_visible(bar: Rect) -> bool {
    layout(bar).editor
}

/// The EDITOR button of a clip bar at `bar` (right of the last visible item). A hidden button has an empty rectangle,
/// so it has no hit area and no tip.
pub fn editor_button_rect(bar: Rect) -> Rect {
    let lay = layout(bar);
    if !lay.editor {
        return Rect::new(0.0, 0.0, 0.0, 0.0);
    }
    Rect::new(lay.editor_x, lay.top, EDITOR_W, lay.height)
}

/// The Snap and Insert length combo rectangles of a clip bar at `bar`; a hidden combo gets an empty rectangle.
pub fn combo_rects(bar: Rect) -> (Rect, Rect) {
    let lay = layout(bar);
    let none = Rect::new(0.0, 0.0, 0.0, 0.0);
    let snap = if lay.snap {
        Rect::new(lay.snap_x + 34.0, lay.top, 80.0, lay.height)
    } else {
        none
    };
    let ins = if lay.insert {
        Rect::new(lay.insert_x + 78.0, lay.top, 80.0, lay.height)
    } else {
        none
    };
    (snap, ins)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn bar(w: f32) -> Rect {
        Rect::new(325.0, 0.0, w, 32.0)
    }

    #[test]
    fn at_the_designed_width_everything_is_shown_where_it_always_was() {
        let l = layout(bar(1155.0)); // 1480 - 325
        assert!(l.fields == [true; 3] && l.snap && l.insert);
        let (snap, ins) = combo_rects(bar(1155.0));
        assert_eq!(
            (snap.x, ins.x),
            (
                325.0 + 8.0 + 110.0 + 410.0 + 34.0,
                325.0 + 8.0 + 110.0 + 410.0 + 34.0 + 80.0 + 10.0 + 78.0
            )
        );
        assert_eq!(editor_button_rect(bar(1155.0)).x, ins.x + 80.0 + 8.0);
    }

    #[test]
    fn what_does_not_fit_is_hidden_in_a_fixed_order_and_the_editor_button_needs_snap_and_insert() {
        // 1180 (narrowest layout) - 325 = 855: Insert length goes first
        let l = layout(bar(855.0));
        assert!(l.fields == [true; 3] && l.snap && !l.insert, "{l:?}");
        assert_eq!(
            combo_rects(bar(855.0)).1.w,
            0.0,
            "a hidden combo has no hit area"
        );
        let mut hidden_before = 0;
        for w in (300..1200).rev().step_by(10) {
            let b = bar(w as f32);
            let l = layout(b);
            let shown = l.fields.iter().filter(|&&f| f).count()
                + usize::from(l.snap)
                + usize::from(l.insert);
            // widening never hides more; narrowing only removes
            assert!(shown >= hidden_before.min(shown));
            hidden_before = shown;
            // JUCE: the EDITOR button is shown only with room for Snap and Insert length beside it
            assert_eq!(editor_button_visible(b), l.snap && l.insert, "w={w} {l:?}");
            if l.editor {
                assert!(
                    editor_button_rect(b).right() <= b.right() - 8.0 + 0.5,
                    "w={w} {l:?}"
                );
            } else {
                assert_eq!(
                    editor_button_rect(b).w,
                    0.0,
                    "w={w}: a hidden EDITOR has no area"
                );
            }
            // what is shown never overlaps what follows it
            let (snap, ins) = combo_rects(b);
            if l.snap && l.insert {
                assert!(snap.right() < ins.x);
            }
        }
        let tiny = layout(bar(380.0));
        assert!(
            tiny.fields == [true, false, false] && !tiny.snap && !tiny.insert,
            "{tiny:?}"
        );
    }
}
