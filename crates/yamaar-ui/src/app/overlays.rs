//! Paints the popups, prompts and drag feedback drawn above the current screen.

use super::*;
use crate::palette::radius;

impl StudioApp {
    /// The open dropdown and the open question, over the Dashboard.
    pub(super) fn draw_dashboard_overlays(&self, c: &mut Canvas, f: &UiFonts) {
        if let Some(pop) = &self.popup {
            arr::draw_popup(c, self.theme.palette(), f, pop);
        }
        self.draw_prompt(c, f);
    }

    /// The open question or name field, over the darkened window.
    fn draw_prompt(&self, c: &mut Canvas, f: &UiFonts) {
        let p = self.theme.palette();
        if let Some(pr) = &self.prompt {
            c.fill_rect(
                Rect::new(0.0, 0.0, crate::studio::vw(), crate::studio::vh()),
                yamaar_gfx::Color::BLACK.with_alpha_f(0.45),
            );
            let r = pr.rect();
            c.fill_rounded_rect(r, radius::DIALOG, p.overlay());
            c.stroke_rounded_rect(r, radius::DIALOG, 1.0, p.border);
            draw_text(
                c,
                &f.bold,
                &pr.title,
                Rect::new(r.x + 20.0, r.y + 14.0, r.w - 40.0, 22.0),
                15.0,
                Justify::Left,
                p.text,
            );
            for (k, line) in pr.label.split('\n').enumerate() {
                draw_text(
                    c,
                    &f.regular,
                    line,
                    Rect::new(r.x + 20.0, r.y + 48.0 + 18.0 * k as f32, r.w - 40.0, 20.0),
                    13.0,
                    Justify::Left,
                    p.text_dim,
                );
            }
            if !pr.is_confirm() {
                let fr = pr.field_rect();
                c.fill_rounded_rect(fr, radius::for_rect(fr), p.panel_sunken);
                c.stroke_rounded_rect(fr, radius::for_rect(fr), 1.0, p.accent);
                draw_text(
                    c,
                    &f.regular,
                    &pr.text,
                    Rect::new(fr.x + 8.0, fr.y, fr.w - 16.0, fr.h),
                    13.0,
                    Justify::Left,
                    p.text,
                );
                let tw = f.regular.text_width(&pr.text, 13.0);
                c.fill_rect(
                    Rect::new(
                        (fr.x + 8.0 + tw + 1.0).round(),
                        fr.y + 6.0,
                        1.0,
                        fr.h - 12.0,
                    ),
                    p.text,
                );
            }
            // `on: true` makes this the accent-filled primary action; `material::draw_surface` suppresses the hover
            // wash whenever `selected` (here, `on`) is set, so a hover argument here would be a no-op, as it is for
            // every other "on"/selected control already audited (sidebar, device power, Piano Roll chip "on" look).
            crate::controls::draw_text_button_sized(
                c,
                p,
                f,
                pr.ok_rect(),
                "OK",
                true,
                p.accent,
                false,
                false,
                true,
                13.0,
            );
            let cancel_r = pr.cancel_rect();
            crate::controls::draw_text_button_sized(
                c,
                p,
                f,
                cancel_r,
                "Cancel",
                false,
                p.accent,
                crate::glyphs::point_hovers(self.studio.hover_pos, cancel_r, true),
                false,
                true,
                13.0,
            );
        }
    }

    /// Rubber band, lasso, range, stretch preview and the open dropdown (the original paints these over the arrangement).
    pub(super) fn draw_overlays(&self, c: &mut Canvas, f: &UiFonts) {
        let p = self.theme.palette();
        let g = nav_geometry();
        let area = Rect::new(g.hbar.x, 144.0, g.arr_w, self.visible_rows_h());
        c.save();
        c.clip_rect(area);
        let v = &self.studio.view;
        if let Some((row, a, b)) = self.overlay.range {
            let rows = crate::studio::arrangement_rows(&self.studio);
            if let Some(r) = rows.get(row) {
                let x1 = area.x + ((a.min(b) * v.ppb) - v.scroll_x) as f32;
                let x2 = area.x + ((a.max(b) * v.ppb) - v.scroll_x) as f32;
                let rr = Rect::new(x1, area.y + r.y, x2 - x1, r.base_h);
                c.fill_rect(rr, p.accent.with_alpha_f(0.25));
                c.stroke_rounded_rect(rr, radius::TINY, 1.0, p.accent);
            }
        }
        let rows = crate::studio::arrangement_rows(&self.studio);
        for (i, factor) in &self.overlay.stretch {
            if let (Some(cl), true) = (self.studio.clips.get(*i), *i < self.studio.clips.len()) {
                let r = crate::arrangement::clip_rect(v, &rows[cl.row], cl);
                let rr = Rect::new(area.x + r.x, area.y + r.y, r.w * *factor as f32, r.h);
                c.fill_rounded_rect(rr, radius::for_rect(rr), p.accent.with_alpha_f(0.18));
                c.stroke_rounded_rect(rr, radius::for_rect(rr), 1.5, p.accent);
                draw_text(
                    c,
                    &f.bold,
                    &format!("x{factor:.2}"),
                    Rect::new(rr.x + 4.0, rr.y + 2.0, (rr.w - 8.0).max(0.0), rr.h - 4.0),
                    11.0,
                    Justify::Right,
                    p.text,
                );
            }
        }
        if let Some(m) = self.overlay.marquee {
            c.fill_rect(m, p.accent.with_alpha_f(0.15));
            c.stroke_rounded_rect(m, 0.0, 1.0, p.accent);
        }
        if self.overlay.lasso.len() > 1 {
            let mut path = yamaar_gfx::Path::new();
            path.move_to(self.overlay.lasso[0].0, self.overlay.lasso[0].1);
            for (x, y) in &self.overlay.lasso[1..] {
                path.line_to(*x, *y);
            }
            c.stroke_path(&path, 1.2, p.accent);
        }
        c.restore();
        if let Some(pop) = &self.popup {
            arr::draw_popup(c, p, f, pop);
        }
        self.draw_info_box(c, p, f);
        self.draw_drop_hint(c, p);
        if let Some((name, x, y)) = &self.studio.browser.drag {
            let r = Rect::new(*x + 12.0, *y + 8.0, 150.0, 24.0);
            c.fill_rounded_rect(r, radius::for_rect(r), p.panel_raised.with_alpha_f(0.92));
            c.stroke_rounded_rect(r, radius::for_rect(r), 1.0, p.accent);
            draw_text(
                c,
                &f.regular,
                name,
                Rect::new(r.x + 8.0, r.y, r.w - 16.0, r.h),
                12.0,
                Justify::Left,
                p.text,
            );
        }
        if let Some((name, colour, x, y)) = &self.pattern_ghost {
            let r = Rect::new(*x + 12.0, *y + 8.0, 110.0, 22.0);
            c.fill_rounded_rect(
                r,
                radius::for_rect(r),
                yamaar_gfx::Color::argb(*colour).with_alpha_f(0.85),
            );
            draw_text(
                c,
                &f.bold,
                name,
                Rect::new(r.x + 6.0, r.y, r.w - 12.0, r.h),
                11.5,
                Justify::Centre,
                yamaar_gfx::Color::BLACK,
            );
        }
        self.draw_icon_panel(c, p, f);
        self.draw_mixer_graph(c, p, f);
        self.draw_sends_panel(c, p, f);
        self.draw_prompt(c, f);
    }
}

impl StudioApp {
    /// The placement indicator of the Browser row being dragged (`drop_target.rs`): the snapped start on the arrangement
    /// row the clip would take, or the Mixer insert slot the effect would join. A target that refuses the row is drawn in
    /// the warning colour, so the user sees before releasing that nothing will be placed.
    fn draw_drop_hint(&self, c: &mut Canvas, p: &crate::palette::Palette) {
        use super::drop_target::DropTarget;
        let Some(h) = &self.drop_hint else {
            return;
        };
        let col = if h.ok() { p.accent } else { p.warn };
        match *h {
            DropTarget::Timeline { row, beat, .. } => {
                let rows = crate::studio::arrangement_rows(&self.studio);
                let Some(r) = rows.get(row) else { return };
                let g = nav_geometry();
                let area = Rect::new(g.hbar.x, 144.0, g.arr_w, self.visible_rows_h());
                let v = &self.studio.view;
                let x = area.x + ((beat * v.ppb) - v.scroll_x) as f32;
                c.save();
                c.clip_rect(area);
                // the row that would take it, then the exact snapped start
                c.fill_rect(
                    Rect::new(area.x, area.y + r.y, area.w, r.base_h),
                    col.with_alpha_f(0.10),
                );
                c.fill_rect(Rect::new(x - 1.0, area.y + r.y, 2.0, r.base_h), col);
                c.restore();
            }
            DropTarget::TrackFx { row, slot, .. } => {
                let Some(rect) = self.studio_slot_rect(row, slot) else {
                    return;
                };
                c.fill_rounded_rect(rect, radius::SMALL, col.with_alpha_f(0.22));
                c.stroke_rounded_rect(rect, radius::SMALL, 1.5, col);
            }
            DropTarget::InsertFx { insert, slot, .. } => {
                let Some(rect) = self.insert_slot_rect(insert, slot) else {
                    return;
                };
                c.fill_rounded_rect(rect, radius::SMALL, col.with_alpha_f(0.22));
                c.stroke_rounded_rect(rect, radius::SMALL, 1.5, col);
            }
        }
    }
}
