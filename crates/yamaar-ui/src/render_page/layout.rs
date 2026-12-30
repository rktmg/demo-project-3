//! Geometry of the Render window: a centred dialog with a title bar, a scrolling body of sections (each one a card)
//! and a fixed footer that holds Close, Render and Cancel. The painter and the hit-testing both use this geometry.
//! The form and its rules are `render_page::state`; nothing here changes what a control does.

use super::state::RenderState;
use crate::settings::layout::{text_height, SCROLLBAR_W};
use yamaar_gfx::{Point, Rect};

pub const WINDOW_W: f32 = 560.0;
pub const WINDOW_H: f32 = 660.0;
pub const TITLE_H: f32 = 44.0;
pub const FOOTER_H: f32 = 60.0;
const PAD: f32 = 16.0;
const CARD_INSET: f32 = 12.0;
const CARD_GAP: f32 = 12.0;
const BUTTON_W: f32 = 112.0;
const CLOSE_W: f32 = 96.0;
const BROWSE_W: f32 = 88.0;
const BUTTON_H: f32 = 28.0;

/// The window's rectangle, centred in the `vw` x `vh` Studio window and never larger than it.
pub fn window_rect(vw: f32, vh: f32) -> Rect {
    let w = WINDOW_W.min((vw - 48.0).max(0.0));
    let h = WINDOW_H.min((vh - 96.0).max(0.0));
    Rect::new(((vw - w) * 0.5).floor(), ((vh - h) * 0.5).floor(), w, h)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RCtl {
    Filename,
    Destination,
    /// "Browse...": the system's folder dialog fills the destination.
    Browse,
    Format,
    Rate,
    Depth,
    Channels,
    Range,
    Start,
    End,
    Normalise,
    Dither,
    Tail,
    MaxTail,
    /// One file per track.
    Stems,
    Render,
    Cancel,
    Replace,
    Keep,
    /// Closes the window (the render itself keeps running if one is in progress).
    Close,
}

impl RCtl {
    /// The footer's controls stay put while the body scrolls.
    pub fn in_footer(self) -> bool {
        matches!(
            self,
            RCtl::Close | RCtl::Render | RCtl::Cancel | RCtl::Replace | RCtl::Keep
        )
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum Item {
    /// A section's card background, painted behind the section's other items.
    Card,
    Heading(&'static str),
    Label(&'static str),
    Control(RCtl),
    /// Dim wrapped text (size in px).
    Text(String, f32),
    Progress,
    /// The state line.
    State,
    /// The summary box.
    Summary,
}

#[derive(Clone, Debug)]
pub struct Placed {
    pub item: Item,
    pub rect: Rect,
}

#[derive(Clone, Debug)]
pub struct RenderLayout {
    /// The whole window.
    pub panel: Rect,
    /// The scrolling part between the title bar and the footer.
    pub body: Rect,
    pub footer: Rect,
    pub items: Vec<Placed>,
    pub content_h: f32,
}

impl RenderLayout {
    pub fn control_at(&self, x: f32, y: f32) -> Option<(RCtl, Rect)> {
        let p = Point::new(x, y);
        self.items.iter().find_map(|it| match it.item {
            Item::Control(c) if it.rect.contains(p) => {
                let visible = if c.in_footer() {
                    self.footer.contains(p)
                } else {
                    self.body.contains(p)
                };
                visible.then_some((c, it.rect))
            }
            _ => None,
        })
    }

    pub fn control_rect(&self, c: RCtl) -> Option<Rect> {
        self.items.iter().find_map(|it| match it.item {
            Item::Control(k) if k == c => Some(it.rect),
            _ => None,
        })
    }

    pub fn max_scroll(&self) -> f32 {
        (self.content_h - self.body.h).max(0.0)
    }
}

const NOTE: &str = "Renders audio clips, MIDI (built-in synth), built-in effects, the mixer and automation. \"One file per track (stems)\" writes a file for every track. MP3 and OGG need the ffmpeg program installed.";

enum Form {
    Section(&'static str),
    Row(&'static str, RCtl),
    /// Two rows side by side.
    Duo(&'static str, RCtl, &'static str, RCtl),
    /// A row whose control leaves room for a button at its right.
    RowBtn(&'static str, RCtl, RCtl),
    Full(Item, f32),
}

fn form_for(st: &RenderState) -> Vec<Form> {
    let mut v = vec![
        Form::Section("Output"),
        Form::Row("File name", RCtl::Filename),
        Form::RowBtn("Destination folder", RCtl::Destination, RCtl::Browse),
        Form::Section("Format"),
        Form::Duo("Format", RCtl::Format, "Channels", RCtl::Channels),
        Form::Duo("Sample rate", RCtl::Rate, "Bit depth", RCtl::Depth),
        Form::Section("Range"),
        Form::Row("Range", RCtl::Range),
        Form::Duo(
            "Start (bar.beat.tick)",
            RCtl::Start,
            "End (bar.beat.tick)",
            RCtl::End,
        ),
        Form::Section("Options"),
        Form::Full(Item::Control(RCtl::Normalise), 26.0),
        Form::Full(Item::Control(RCtl::Dither), 26.0),
        Form::Full(Item::Control(RCtl::Tail), 26.0),
        Form::Row("Max tail", RCtl::MaxTail),
        Form::Full(Item::Control(RCtl::Stems), 26.0),
        Form::Full(Item::Text(NOTE.into(), 11.0), text_height(NOTE)),
        Form::Section("Status"),
        Form::Full(Item::Progress, 16.0),
        Form::Full(Item::State, text_height(&st.state_text).max(18.0)),
    ];
    if !st.summary.is_empty() {
        v.push(Form::Full(Item::Summary, text_height(&st.summary) + 10.0));
    }
    v
}

/// Inserts the card behind a section's items, once the section's height is known.
fn close_card(items: &mut Vec<Placed>, start: (usize, f32), y_end: f32, top: f32, x: f32, w: f32) {
    let (idx, y0) = start;
    let rect = Rect::new(x, top + y0, w, y_end + 4.0 - y0);
    items.insert(
        idx,
        Placed {
            item: Item::Card,
            rect,
        },
    );
}

pub fn compute(area: Rect, st: &RenderState) -> RenderLayout {
    let body = Rect::new(
        area.x,
        area.y + TITLE_H,
        area.w,
        (area.h - TITLE_H - FOOTER_H).max(0.0),
    );
    let footer = Rect::new(area.x, area.bottom() - FOOTER_H, area.w, FOOTER_H);
    let card_x = body.x + PAD;
    let card_w = (body.w - SCROLLBAR_W - 2.0 * PAD).max(100.0);
    let inner_x = card_x + CARD_INSET;
    let inner_w = (card_w - 2.0 * CARD_INSET).max(60.0);
    let col_w = ((inner_w - 12.0) * 0.5).floor();
    let top = body.y + PAD - st.scroll;
    let mut y = 0.0_f32;
    let mut items = Vec::new();
    let mut section: Option<(usize, f32)> = None;
    for f in form_for(st) {
        match f {
            Form::Section(t) => {
                if let Some(s) = section.take() {
                    close_card(&mut items, s, y, top, card_x, card_w);
                    y += CARD_GAP;
                }
                section = Some((items.len(), y));
                items.push(Placed {
                    item: Item::Heading(t),
                    rect: Rect::new(inner_x, top + y + 10.0, inner_w, 18.0),
                });
                y += 10.0 + 18.0 + 8.0;
            }
            Form::Full(item, h) => {
                items.push(Placed {
                    item,
                    rect: Rect::new(inner_x, top + y, inner_w, h),
                });
                y += h + 8.0;
            }
            Form::Row(label, ctl) => {
                items.push(Placed {
                    item: Item::Label(label),
                    rect: Rect::new(inner_x, top + y, inner_w, 16.0),
                });
                items.push(Placed {
                    item: Item::Control(ctl),
                    rect: Rect::new(inner_x, top + y + 16.0, inner_w, 26.0),
                });
                y += 26.0 + 16.0 + 8.0;
            }
            Form::Duo(la, ca, lb, cb) => {
                for (k, (label, ctl)) in [(la, ca), (lb, cb)].into_iter().enumerate() {
                    let x = inner_x + k as f32 * (col_w + 12.0);
                    items.push(Placed {
                        item: Item::Label(label),
                        rect: Rect::new(x, top + y, col_w, 16.0),
                    });
                    items.push(Placed {
                        item: Item::Control(ctl),
                        rect: Rect::new(x, top + y + 16.0, col_w, 26.0),
                    });
                }
                y += 26.0 + 16.0 + 8.0;
            }
            Form::RowBtn(label, ctl, btn) => {
                items.push(Placed {
                    item: Item::Label(label),
                    rect: Rect::new(inner_x, top + y, inner_w, 16.0),
                });
                items.push(Placed {
                    item: Item::Control(ctl),
                    rect: Rect::new(inner_x, top + y + 16.0, inner_w - BROWSE_W - 8.0, 26.0),
                });
                items.push(Placed {
                    item: Item::Control(btn),
                    rect: Rect::new(inner_x + inner_w - BROWSE_W, top + y + 16.0, BROWSE_W, 26.0),
                });
                y += 26.0 + 16.0 + 8.0;
            }
        }
    }
    if let Some(s) = section.take() {
        close_card(&mut items, s, y, top, card_x, card_w);
    }
    // the footer: Close on the left; Render and Cancel (or Replace and Keep, while asking) on the right
    let fy = footer.y + (FOOTER_H - BUTTON_H) * 0.5;
    let cancel_x = area.right() - PAD - BUTTON_W;
    let render_x = cancel_x - 8.0 - BUTTON_W;
    items.push(Placed {
        item: Item::Control(RCtl::Close),
        rect: Rect::new(area.x + PAD, fy, CLOSE_W, BUTTON_H),
    });
    let (left, right) = if st.confirm.is_some() {
        (RCtl::Replace, RCtl::Keep)
    } else {
        (RCtl::Render, RCtl::Cancel)
    };
    items.push(Placed {
        item: Item::Control(left),
        rect: Rect::new(render_x, fy, BUTTON_W, BUTTON_H),
    });
    items.push(Placed {
        item: Item::Control(right),
        rect: Rect::new(cancel_x, fy, BUTTON_W, BUTTON_H),
    });
    RenderLayout {
        panel: area,
        body,
        footer,
        items,
        content_h: y + 2.0 * PAD,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn area() -> Rect {
        window_rect(1480.0, 900.0)
    }

    #[test]
    fn the_window_is_centred_and_fits_the_studio_window() {
        let w = window_rect(1480.0, 900.0);
        assert_eq!(w.x + w.w * 0.5, 740.0);
        assert!((w.y + w.h * 0.5 - 450.0).abs() <= 1.0);
        let small = window_rect(400.0, 300.0);
        assert!(small.w <= 400.0 - 48.0 && small.h <= 300.0 - 96.0);
    }

    #[test]
    fn rows_are_stacked_with_their_labels_inside_a_card() {
        let st = RenderState::new("p");
        let l = compute(area(), &st);
        let name = l.control_rect(RCtl::Filename).unwrap();
        let dest = l.control_rect(RCtl::Destination).unwrap();
        assert_eq!(name.h, 26.0);
        assert_eq!(dest.y - name.y, 26.0 + 16.0 + 8.0);
        assert_eq!(name.x, l.body.x + PAD + CARD_INSET);
        assert_eq!(
            name.w,
            l.body.w - SCROLLBAR_W - 2.0 * PAD - 2.0 * CARD_INSET
        );
    }

    #[test]
    fn browse_sits_beside_the_destination_field() {
        let st = RenderState::new("p");
        let l = compute(area(), &st);
        let dest = l.control_rect(RCtl::Destination).unwrap();
        let browse = l.control_rect(RCtl::Browse).unwrap();
        assert_eq!(dest.y, browse.y);
        assert!(dest.right() < browse.x);
        assert_eq!(browse.w, BROWSE_W);
    }

    #[test]
    fn every_section_has_a_card_behind_it() {
        let st = RenderState::new("p");
        let l = compute(area(), &st);
        let cards = l.items.iter().filter(|i| i.item == Item::Card).count();
        let headings = l
            .items
            .iter()
            .filter(|i| matches!(i.item, Item::Heading(_)))
            .count();
        assert_eq!(cards, 5);
        assert_eq!(headings, cards);
    }

    #[test]
    fn the_footer_buttons_are_outside_the_scrolling_body() {
        let st = RenderState::new("p");
        let l = compute(area(), &st);
        for c in [RCtl::Close, RCtl::Render, RCtl::Cancel] {
            let r = l.control_rect(c).unwrap();
            assert!(l.footer.contains(Point::new(r.x + 2.0, r.y + 2.0)), "{c:?}");
            assert!(!l.body.contains(Point::new(r.x + 2.0, r.y + 2.0)), "{c:?}");
        }
    }

    #[test]
    fn the_footer_buttons_share_a_row() {
        let st = RenderState::new("p");
        let l = compute(area(), &st);
        let (a, b) = (
            l.control_rect(RCtl::Render).unwrap(),
            l.control_rect(RCtl::Cancel).unwrap(),
        );
        assert_eq!(a.y, b.y);
        assert!(a.right() < b.x);
        assert!(l.control_rect(RCtl::Close).unwrap().right() < a.x);
    }

    #[test]
    fn confirmation_replaces_the_render_buttons() {
        let mut st = RenderState::new("p");
        let l = compute(area(), &st);
        assert!(l.control_rect(RCtl::Render).is_some());
        assert!(l.control_rect(RCtl::Replace).is_none());
        let form = st.build(&crate::render_page::RenderContext {
            sig_num: 4,
            loop_start: 0.0,
            loop_end: 0.0,
            selected: None,
        });
        st.ask_replace(form.unwrap(), "/x/a.wav");
        let l = compute(area(), &st);
        assert!(l.control_rect(RCtl::Render).is_none());
        assert!(l.control_rect(RCtl::Replace).is_some() && l.control_rect(RCtl::Keep).is_some());
    }

    #[test]
    fn a_short_window_scrolls_and_scrolling_moves_the_rows() {
        let mut st = RenderState::new("p");
        let short = Rect::new(0.0, 52.0, 560.0, 300.0);
        let a = compute(short, &st);
        assert!(a.max_scroll() > 0.0);
        st.scroll = 40.0;
        let b = compute(short, &st);
        assert_eq!(
            a.control_rect(RCtl::Rate).unwrap().y - b.control_rect(RCtl::Rate).unwrap().y,
            40.0
        );
        // the footer does not move
        assert_eq!(
            a.control_rect(RCtl::Render).unwrap().y,
            b.control_rect(RCtl::Render).unwrap().y
        );
    }

    #[test]
    fn hit_testing_finds_controls_only_where_they_are_drawn() {
        let st = RenderState::new("p");
        let l = compute(area(), &st);
        let r = l.control_rect(RCtl::Format).unwrap();
        assert_eq!(
            l.control_at(r.x + 3.0, r.y + 3.0).map(|c| c.0),
            Some(RCtl::Format)
        );
        assert_eq!(l.control_at(1.0, 1.0), None);
    }

    #[test]
    fn a_long_state_line_gets_more_rows() {
        let mut st = RenderState::new("p");
        let h = |st: &RenderState| {
            let l = compute(area(), st);
            l.items
                .iter()
                .find(|i| i.item == Item::State)
                .unwrap()
                .rect
                .h
        };
        let short = h(&st);
        st.finish_error(
            "The file name contains characters that are not allowed (\\ / : * ? \" < > |).",
            "",
        );
        assert!(h(&st) > short);
    }

    #[test]
    fn the_summary_box_appears_with_text() {
        let mut st = RenderState::new("p");
        assert!(!compute(area(), &st)
            .items
            .iter()
            .any(|i| i.item == Item::Summary));
        st.finish("Done. The file was written.", "File: x");
        assert!(compute(area(), &st)
            .items
            .iter()
            .any(|i| i.item == Item::Summary));
    }
}
