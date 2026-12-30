//! Quick Start: every quick action as a card with what it does.

use super::ctl::{Ctl, CtlLook};
use super::kit::{Kit, ACTION_GLYPHS, GAP, PAD, T_BODY, T_TITLE};
use super::surface::{body_top, cell, column};
use super::*;
use crate::lcd::Justify;
use crate::palette::icon;
use yamaar_gfx::Rect;

const TILE_H: f32 = 136.0;

fn tile(i: usize) -> Rect {
    let area = column();
    let n = ((area.1 + GAP) / (250.0 + GAP)).floor().clamp(2.0, 4.0) as usize;
    cell(area, n, GAP, body_top(), TILE_H, i)
}

pub(crate) fn controls() -> Vec<Ctl> {
    QUICK_LABELS
        .iter()
        .enumerate()
        .map(|(i, (label, a))| Ctl::new(*label, a.clone(), tile(i), CtlLook::Own))
        .collect()
}

pub(crate) fn bottom() -> f32 {
    tile(QUICK_LABELS.len() - 1).bottom()
}

pub(crate) fn draw(k: &mut Kit) {
    for (i, (label, _)) in QUICK_LABELS.iter().enumerate() {
        let r = tile(i);
        let hue = k.action_hue(i);
        k.strip_card(r, hue, false);
        let side = icon::PLATE;
        k.plate(
            Rect::new(r.x + PAD, r.y + PAD + 2.0, side, side),
            ACTION_GLYPHS[i],
            hue,
        );
        let x = r.x + PAD + side + 12.0;
        let head = Rect::new(x, r.y + PAD + 2.0, r.right() - x - PAD, side);
        k.text(true, label, head, T_TITLE, Justify::Left, k.p.text);
        let text = Rect::new(r.x + PAD, head.bottom() + 12.0, r.w - 2.0 * PAD, 60.0);
        k.para(QUICK_DESCRIPTIONS[i], text, T_BODY, 3, k.p.text_dim);
    }
}
