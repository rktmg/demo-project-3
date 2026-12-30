//! The layout engine: flexible row/column layouts with weights, min/max constraints, margins, padding, gaps, alignment and
//! justification, plus a stack layout. It is pure geometry (no widgets), so it is unit-testable on its own.

use yamaar_gfx::{Insets, Rect, Size};

/// A size request along one axis.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Dim {
    /// Use the widget's preferred (content) size.
    Auto,
    /// Exactly this many logical pixels.
    Px(f32),
    /// Share the remaining space, proportionally to this weight.
    Fill(f32),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Direction {
    Row,
    #[default]
    Column,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Align {
    Start,
    Center,
    End,
    #[default]
    Stretch,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Justify {
    #[default]
    Start,
    Center,
    End,
    SpaceBetween,
}

/// Container configuration for flex layouts.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FlexConfig {
    pub dir: Direction,
    pub gap: f32,
    pub padding: Insets,
    /// Cross-axis alignment of children (children may override with `align_self`).
    pub align: Align,
    pub justify: Justify,
}
impl Default for FlexConfig {
    fn default() -> Self {
        FlexConfig {
            dir: Direction::Column,
            gap: 0.0,
            padding: Insets::ZERO,
            align: Align::Stretch,
            justify: Justify::Start,
        }
    }
}

/// Per-child layout request.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LayoutSpec {
    pub width: Dim,
    pub height: Dim,
    pub min: Size,
    pub max: Size,
    pub margin: Insets,
    pub align_self: Option<Align>,
    /// Alignment inside a *stack* parent (horizontal, vertical).
    pub stack_align: (Align, Align),
}
impl Default for LayoutSpec {
    fn default() -> Self {
        LayoutSpec {
            width: Dim::Auto,
            height: Dim::Auto,
            min: Size::new(0.0, 0.0),
            max: Size::new(f32::INFINITY, f32::INFINITY),
            margin: Insets::ZERO,
            align_self: None,
            stack_align: (Align::Start, Align::Start),
        }
    }
}
impl LayoutSpec {
    pub fn auto() -> Self {
        Self::default()
    }
    pub fn fill() -> Self {
        LayoutSpec {
            width: Dim::Fill(1.0),
            height: Dim::Fill(1.0),
            ..Self::default()
        }
    }
    pub fn fixed(w: f32, h: f32) -> Self {
        LayoutSpec {
            width: Dim::Px(w),
            height: Dim::Px(h),
            ..Self::default()
        }
    }
    pub fn w(mut self, w: f32) -> Self {
        self.width = Dim::Px(w);
        self
    }
    pub fn h(mut self, h: f32) -> Self {
        self.height = Dim::Px(h);
        self
    }
    pub fn fill_w(mut self, weight: f32) -> Self {
        self.width = Dim::Fill(weight);
        self
    }
    pub fn fill_h(mut self, weight: f32) -> Self {
        self.height = Dim::Fill(weight);
        self
    }
    pub fn margin(mut self, m: Insets) -> Self {
        self.margin = m;
        self
    }
    pub fn min_size(mut self, w: f32, h: f32) -> Self {
        self.min = Size::new(w, h);
        self
    }
    pub fn max_size(mut self, w: f32, h: f32) -> Self {
        self.max = Size::new(w, h);
        self
    }
    pub fn align(mut self, a: Align) -> Self {
        self.align_self = Some(a);
        self
    }
    pub fn stack(mut self, h: Align, v: Align) -> Self {
        self.stack_align = (h, v);
        self
    }
}

/// What the layout solver needs to know about one child.
#[derive(Clone, Copy, Debug)]
pub struct Item {
    pub spec: LayoutSpec,
    /// Preferred (intrinsic) size, excluding margin.
    pub pref: Size,
}

fn clamp(v: f32, lo: f32, hi: f32) -> f32 {
    v.max(lo).min(hi.max(lo))
}

/// Preferred size of a flex container holding `items`.
pub fn flex_preferred(cfg: &FlexConfig, items: &[Item]) -> Size {
    let horizontal = cfg.dir == Direction::Row;
    let (mut main, mut cross) = (0.0f32, 0.0f32);
    for it in items {
        let (pm, pc, mm, mc) = if horizontal {
            (
                it.pref.w,
                it.pref.h,
                it.spec.margin.horizontal(),
                it.spec.margin.vertical(),
            )
        } else {
            (
                it.pref.h,
                it.pref.w,
                it.spec.margin.vertical(),
                it.spec.margin.horizontal(),
            )
        };
        let (dm, lo_m, hi_m) = if horizontal {
            (it.spec.width, it.spec.min.w, it.spec.max.w)
        } else {
            (it.spec.height, it.spec.min.h, it.spec.max.h)
        };
        let base = match dm {
            Dim::Px(v) => v,
            _ => pm,
        };
        let dc = if horizontal {
            it.spec.height
        } else {
            it.spec.width
        };
        let cbase = match dc {
            Dim::Px(v) => v,
            _ => pc,
        };
        main += clamp(base, lo_m, hi_m) + mm;
        cross = cross.max(cbase + mc);
    }
    if !items.is_empty() {
        main += cfg.gap * (items.len() - 1) as f32;
    }
    if horizontal {
        Size::new(
            main + cfg.padding.horizontal(),
            cross + cfg.padding.vertical(),
        )
    } else {
        Size::new(
            cross + cfg.padding.horizontal(),
            main + cfg.padding.vertical(),
        )
    }
}

/// Lay `items` out inside `avail`; writes one rectangle per item (margins excluded) into `out`.
pub fn solve_flex(cfg: &FlexConfig, avail: Rect, items: &[Item], out: &mut Vec<Rect>) {
    out.clear();
    let inner = avail.deflate(cfg.padding);
    let horizontal = cfg.dir == Direction::Row;
    let main_len = if horizontal { inner.w } else { inner.h };
    let cross_len = if horizontal { inner.h } else { inner.w };
    let n = items.len();
    let gaps = if n > 1 { cfg.gap * (n - 1) as f32 } else { 0.0 };

    // Per-item main-axis data.
    let mut size = vec![0.0f32; n];
    let mut weight = vec![0.0f32; n];
    let mut frozen = vec![true; n];
    let mut fixed_total = gaps;
    for (i, it) in items.iter().enumerate() {
        let (dm, pm, lo, hi, mm) = if horizontal {
            (
                it.spec.width,
                it.pref.w,
                it.spec.min.w,
                it.spec.max.w,
                it.spec.margin.horizontal(),
            )
        } else {
            (
                it.spec.height,
                it.pref.h,
                it.spec.min.h,
                it.spec.max.h,
                it.spec.margin.vertical(),
            )
        };
        match dm {
            Dim::Px(v) => size[i] = clamp(v, lo, hi),
            Dim::Auto => size[i] = clamp(pm, lo, hi),
            Dim::Fill(w) => {
                weight[i] = w.max(0.0);
                frozen[i] = false;
            }
        }
        fixed_total += mm + if frozen[i] { size[i] } else { 0.0 };
    }
    // Distribute the remainder among Fill items, honouring min/max by freezing violators.
    let mut remaining = (main_len - fixed_total).max(0.0);
    loop {
        let total_w: f32 = (0..n).filter(|&i| !frozen[i]).map(|i| weight[i]).sum();
        if total_w <= 0.0 {
            break;
        }
        let mut violated = false;
        for i in 0..n {
            if frozen[i] {
                continue;
            }
            let share = remaining * weight[i] / total_w;
            let (lo, hi) = if horizontal {
                (items[i].spec.min.w, items[i].spec.max.w)
            } else {
                (items[i].spec.min.h, items[i].spec.max.h)
            };
            let c = clamp(share, lo, hi);
            if (c - share).abs() > 1e-4 {
                size[i] = c;
                frozen[i] = true;
                remaining = (remaining - c).max(0.0);
                violated = true;
                break; // recompute shares with the new remainder
            }
        }
        if !violated {
            for i in 0..n {
                if !frozen[i] {
                    size[i] = remaining * weight[i] / total_w;
                    frozen[i] = true;
                }
            }
            break;
        }
    }
    let used: f32 = (0..n)
        .map(|i| {
            size[i]
                + if horizontal {
                    items[i].spec.margin.horizontal()
                } else {
                    items[i].spec.margin.vertical()
                }
        })
        .sum::<f32>()
        + gaps;
    let free = (main_len - used).max(0.0);
    let has_fill = items.iter().any(|it| {
        matches!(
            if horizontal {
                it.spec.width
            } else {
                it.spec.height
            },
            Dim::Fill(_)
        )
    });
    let (mut pos, extra_gap) = match (cfg.justify, has_fill) {
        (_, true) | (Justify::Start, _) => (0.0, 0.0),
        (Justify::Center, _) => (free * 0.5, 0.0),
        (Justify::End, _) => (free, 0.0),
        (Justify::SpaceBetween, _) => (0.0, if n > 1 { free / (n - 1) as f32 } else { 0.0 }),
    };
    for (i, it) in items.iter().enumerate() {
        let m = it.spec.margin;
        let (m_main_a, m_main_b, m_cross_a, m_cross_b) = if horizontal {
            (m.left, m.right, m.top, m.bottom)
        } else {
            (m.top, m.bottom, m.left, m.right)
        };
        let (dc, pc, lo_c, hi_c) = if horizontal {
            (it.spec.height, it.pref.h, it.spec.min.h, it.spec.max.h)
        } else {
            (it.spec.width, it.pref.w, it.spec.min.w, it.spec.max.w)
        };
        let align = it.spec.align_self.unwrap_or(cfg.align);
        let avail_cross = (cross_len - m_cross_a - m_cross_b).max(0.0);
        let csize = match dc {
            Dim::Px(v) => clamp(v, lo_c, hi_c),
            Dim::Fill(_) => clamp(avail_cross, lo_c, hi_c),
            Dim::Auto => {
                if align == Align::Stretch {
                    clamp(avail_cross, lo_c, hi_c)
                } else {
                    clamp(pc, lo_c, hi_c)
                }
            }
        };
        let coff = match align {
            Align::Start | Align::Stretch => 0.0,
            Align::Center => (avail_cross - csize) * 0.5,
            Align::End => avail_cross - csize,
        };
        let main_start = pos + m_main_a;
        let cross_start = m_cross_a + coff;
        let r = if horizontal {
            Rect::new(inner.x + main_start, inner.y + cross_start, size[i], csize)
        } else {
            Rect::new(inner.x + cross_start, inner.y + main_start, csize, size[i])
        };
        out.push(r);
        pos += m_main_a + size[i] + m_main_b + cfg.gap + extra_gap;
    }
}

/// Stack layout: every child is placed independently inside `avail` (deflated by `padding`).
pub fn solve_stack(padding: Insets, avail: Rect, items: &[Item], out: &mut Vec<Rect>) {
    out.clear();
    let inner = avail.deflate(padding);
    for it in items {
        let m = it.spec.margin;
        let aw = (inner.w - m.horizontal()).max(0.0);
        let ah = (inner.h - m.vertical()).max(0.0);
        let w = match it.spec.width {
            Dim::Px(v) => v,
            Dim::Auto => it.pref.w,
            Dim::Fill(_) => aw,
        };
        let h = match it.spec.height {
            Dim::Px(v) => v,
            Dim::Auto => it.pref.h,
            Dim::Fill(_) => ah,
        };
        let w = clamp(w, it.spec.min.w, it.spec.max.w);
        let h = clamp(h, it.spec.min.h, it.spec.max.h);
        let (ha, va) = it.spec.stack_align;
        let x = match ha {
            Align::Start | Align::Stretch => 0.0,
            Align::Center => (aw - w) * 0.5,
            Align::End => aw - w,
        };
        let y = match va {
            Align::Start | Align::Stretch => 0.0,
            Align::Center => (ah - h) * 0.5,
            Align::End => ah - h,
        };
        out.push(Rect::new(inner.x + m.left + x, inner.y + m.top + y, w, h));
    }
}
