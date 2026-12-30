//! Popup menus (dropdown lists and context menus): layout, painting and navigation.

use yamaar_gfx::{Canvas, Font, HAlign, Point, Rect, Size, Weight};

use crate::icons::Icon;
use crate::theme::Theme;
use crate::widget::WidgetId;

#[derive(Clone, Debug)]
pub struct MenuItem {
    /// Application-defined id (reported with context-menu actions).
    pub id: u32,
    pub label: String,
    pub shortcut: String,
    pub enabled: bool,
    pub separator: bool,
    pub checked: bool,
}

impl MenuItem {
    pub fn new(id: u32, label: &str) -> Self {
        MenuItem {
            id,
            label: label.to_string(),
            shortcut: String::new(),
            enabled: true,
            separator: false,
            checked: false,
        }
    }
    pub fn separator() -> Self {
        MenuItem {
            id: 0,
            label: String::new(),
            shortcut: String::new(),
            enabled: false,
            separator: true,
            checked: false,
        }
    }
    pub fn shortcut(mut self, s: &str) -> Self {
        self.shortcut = s.to_string();
        self
    }
    pub fn disabled(mut self) -> Self {
        self.enabled = false;
        self
    }
    pub fn checked(mut self, c: bool) -> Self {
        self.checked = c;
        self
    }
}

#[derive(Debug)]
pub struct Popup {
    pub owner: WidgetId,
    pub items: Vec<MenuItem>,
    pub rect: Rect,
    pub hover: Option<usize>,
    pub selected: Option<usize>,
    /// Dropdown popups report the chosen *index*; context menus report the item id.
    pub is_dropdown: bool,
    item_h: f32,
    sep_h: f32,
    pad: f32,
}

impl Popup {
    fn measure(theme: &Theme, items: &[MenuItem], min_width: f32) -> Size {
        let font = Font::global();
        let (fs, _) = theme.text_style(crate::theme::TextRole::Body);
        let mut w = min_width;
        for it in items {
            let sc = if it.shortcut.is_empty() {
                0.0
            } else {
                font.measure(&it.shortcut, fs) + 24.0
            };
            w = w.max(font.measure(&it.label, fs) + sc + 2.0 * theme.metrics.space_lg + 18.0);
        }
        let mut h = 2.0 * 4.0;
        for it in items {
            h += if it.separator {
                9.0
            } else {
                theme.metrics.menu_item_height
            };
        }
        Size::new(w, h)
    }

    /// A menu below `anchor` (flips above / clamps if it would leave the window).
    pub fn below(
        theme: &Theme,
        owner: WidgetId,
        items: Vec<MenuItem>,
        anchor: Rect,
        min_width: f32,
        selected: Option<usize>,
        win: Size,
        is_dropdown: bool,
    ) -> Popup {
        let sz = Self::measure(theme, &items, min_width);
        let mut x = anchor.x;
        let mut y = anchor.bottom() + 2.0;
        if y + sz.h > win.h && anchor.y - sz.h - 2.0 >= 0.0 {
            y = anchor.y - sz.h - 2.0;
        }
        if x + sz.w > win.w {
            x = (win.w - sz.w).max(0.0);
        }
        Popup {
            owner,
            items,
            rect: Rect::new(x, y.max(0.0), sz.w, sz.h),
            hover: selected,
            selected,
            is_dropdown,
            item_h: theme.metrics.menu_item_height,
            sep_h: 9.0,
            pad: 4.0,
        }
    }

    /// A menu with its top-left corner at `at` (context menu).
    pub fn at(theme: &Theme, owner: WidgetId, items: Vec<MenuItem>, at: Point, win: Size) -> Popup {
        let sz = Self::measure(theme, &items, 140.0);
        let x = if at.x + sz.w > win.w {
            (win.w - sz.w).max(0.0)
        } else {
            at.x
        };
        let y = if at.y + sz.h > win.h {
            (win.h - sz.h).max(0.0)
        } else {
            at.y
        };
        Popup {
            owner,
            items,
            rect: Rect::new(x, y, sz.w, sz.h),
            hover: None,
            selected: None,
            is_dropdown: false,
            item_h: theme.metrics.menu_item_height,
            sep_h: 9.0,
            pad: 4.0,
        }
    }

    fn item_rect(&self, index: usize) -> Rect {
        let mut y = self.rect.y + self.pad;
        for (i, it) in self.items.iter().enumerate() {
            let h = if it.separator {
                self.sep_h
            } else {
                self.item_h
            };
            if i == index {
                return Rect::new(self.rect.x + 3.0, y, self.rect.w - 6.0, h);
            }
            y += h;
        }
        Rect::ZERO
    }

    pub fn item_at(&self, p: Point) -> Option<usize> {
        if !self.rect.contains(p) {
            return None;
        }
        (0..self.items.len()).find(|&i| {
            self.item_rect(i).contains(p) && !self.items[i].separator && self.items[i].enabled
        })
    }

    /// Move the keyboard highlight by `dir` (+1/-1), skipping separators and disabled items.
    pub fn step(&mut self, dir: i32) {
        let n = self.items.len() as i32;
        if n == 0 {
            return;
        }
        let mut i = self
            .hover
            .map_or(if dir > 0 { -1 } else { n }, |h| h as i32);
        for _ in 0..n {
            i = (i + dir).rem_euclid(n);
            let it = &self.items[i as usize];
            if it.enabled && !it.separator {
                self.hover = Some(i as usize);
                return;
            }
        }
    }

    pub fn paint(&self, c: &mut Canvas, theme: &Theme) {
        let col = &theme.colors;
        let m = &theme.metrics;
        c.draw_shadow(self.rect, m.radius_md, m.shadow_popup);
        c.fill_rounded_rect(self.rect, m.radius_md, col.raised);
        c.stroke_rounded_rect(self.rect, m.radius_md, 1.0, col.border_strong);
        let (fs, _) = theme.text_style(crate::theme::TextRole::Body);
        for (i, it) in self.items.iter().enumerate() {
            let r = self.item_rect(i);
            if it.separator {
                c.hline(r.x + 6.0, r.right() - 6.0, r.y + r.h * 0.5, col.border);
                continue;
            }
            let hot = self.hover == Some(i) && it.enabled;
            if hot {
                c.fill_rounded_rect(r, m.radius_sm, col.accent);
            }
            let tc = if !it.enabled {
                col.text_disabled
            } else if hot {
                col.text_on_accent
            } else {
                col.text
            };
            if it.checked || (self.is_dropdown && self.selected == Some(i)) {
                Icon::Check.draw(
                    c,
                    Rect::new(r.x + 4.0, r.y + (r.h - 12.0) * 0.5, 12.0, 12.0),
                    tc,
                );
            }
            c.draw_text_in(
                Rect::new(r.x + 22.0, r.y, r.w - 26.0, r.h),
                &it.label,
                fs,
                Weight::Regular,
                tc,
                HAlign::Left,
            );
            if !it.shortcut.is_empty() {
                let sc = if hot {
                    col.text_on_accent
                } else {
                    col.text_secondary
                };
                c.draw_text_in(
                    Rect::new(r.x + 22.0, r.y, r.w - 30.0, r.h),
                    &it.shortcut,
                    theme.typography.caption,
                    Weight::Regular,
                    if it.enabled { sc } else { col.text_disabled },
                    HAlign::Right,
                );
            }
        }
    }
}
