//! Audio Editor layout rules, a port of `Components/AudioEditor/AudioEditorLayout.h` (JUCE v12).
//!
//! The editor fits its zone at every supported size without scrolling to reach a control: the toolbar is always one row (when
//! it is too long it folds: clip name hidden, menu names hidden, the zoom buttons and the Waveform / Spectral switch into one
//! View menu, smaller gaps, the settings menus into one), the waveform keeps at least [`MIN_LANES_HEIGHT`] px of lanes, and the
//! settings column is shown only where it fits beside a wide waveform; otherwise the same pages open as pop-overs.
//! Sizes are whole logical pixels, as in the original.

/// An integer rectangle (the original's `aelayout::Rect`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct IRect {
    pub x: i32,
    pub y: i32,
    pub w: i32,
    pub h: i32,
}

impl IRect {
    pub const fn new(x: i32, y: i32, w: i32, h: i32) -> IRect {
        IRect { x, y, w, h }
    }
    pub fn right(&self) -> i32 {
        self.x + self.w
    }
    pub fn bottom(&self) -> i32 {
        self.y + self.h
    }
    pub fn empty(&self) -> bool {
        self.w <= 0 || self.h <= 0
    }
    pub fn overlaps(&self, o: &IRect) -> bool {
        !self.empty()
            && !o.empty()
            && self.x < o.right()
            && o.x < self.right()
            && self.y < o.bottom()
            && o.y < self.bottom()
    }
    pub fn inside(&self, o: &IRect) -> bool {
        self.x >= o.x && self.y >= o.y && self.right() <= o.right() && self.bottom() <= o.bottom()
    }
}

/// Toolbar items, in the original's order.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LItem {
    ClipLabel,
    Undo,
    Redo,
    Cut,
    Copy,
    Paste,
    Delete,
    Split,
    TrimMenu,
    FadesMenu,
    ProcessMenu,
    TempoMenu,
    EditMenu,
    Play,
    Loop,
    ViewToggle,
    ZoomOut,
    ZoomIn,
    ZoomMenu,
    Fit,
    InspectorToggle,
    /// The Mixer Insert of the clip, between Loop and the Spectral view (hidden when the window is too narrow).
    InsertSel,
}

pub const ITEM_COUNT: usize = 22;

/// Width of the Insert selector in the toolbar.
pub const INSERT_SEL_W: i32 = 44;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SizeClass {
    Minimum,
    Narrow,
    Standard,
    Large,
}

pub const BUTTON: i32 = 28;
pub const CLIP_LABEL_W: i32 = 160;
pub const MENU_ICON_W: i32 = 40;
pub const EDIT_MENU_W: i32 = 60;
pub const TRIM_NAMED_W: i32 = 76;
pub const FADES_NAMED_W: i32 = 84;
pub const PROCESS_NAMED_W: i32 = 98;
pub const TEMPO_NAMED_W: i32 = 88;
pub const PAD_X: i32 = 6;
pub const INSPECTOR_W: i32 = 248;
pub const INSPECTOR_TABS_H: i32 = 26;
pub const TALLEST_PAGE_H: i32 = 132;
pub const MIN_WAVE_WIDTH_BESIDE_INSPECTOR: i32 = 640;
pub const MIN_LANES_HEIGHT: i32 = 52;
pub const MINIMUM_CLASS_HEIGHT: i32 = 170;
pub const LARGE_CLASS_HEIGHT: i32 = 480;
pub const NARROW_CLASS_WIDTH: i32 = 900;

#[derive(Clone, Debug)]
pub struct Layout {
    pub size_class: SizeClass,
    /// 0 = nothing folded ... 5 = everything folded.
    pub fold_level: i32,
    /// The menus show their names (otherwise icon + arrow).
    pub menu_names: bool,
    /// Empty = not shown at this size.
    pub items: [IRect; ITEM_COUNT],
    pub toolbar: IRect,
    pub wave: IRect,
    pub scroll_bar: IRect,
    pub inspector: IRect,
    /// The settings pages are in a column; otherwise they open as pop-overs.
    pub inspector_column: bool,
    pub ruler_h: i32,
    pub marker_h: i32,
    /// What is left for the waveform lanes.
    pub lanes_h: i32,
    /// One lane for both channels (too short for two).
    pub mixed_lane: bool,
}

impl Layout {
    pub fn item(&self, i: LItem) -> IRect {
        self.items[i as usize]
    }
    pub fn shown(&self, i: LItem) -> bool {
        !self.item(i).empty()
    }
}

struct Entry {
    item: LItem,
    w: i32,
    group: i32,
    right: bool,
}

/// `aelayout::compute` without the Insert selector.
pub fn compute(width: i32, height: i32, inspector_wanted: bool) -> Layout {
    compute_with(width, height, inspector_wanted, false)
}

/// `aelayout::compute`; with `insert_slot` the Insert selector sits right after Loop, before the Spectral view. A window too
/// narrow for it even fully folded leaves it out, so it never covers the View menu.
pub fn compute_with(width: i32, height: i32, inspector_wanted: bool, insert_slot: bool) -> Layout {
    let width = width.max(0);
    let height = height.max(0);
    let size_class = if height < MINIMUM_CLASS_HEIGHT {
        SizeClass::Minimum
    } else if width < NARROW_CLASS_WIDTH {
        SizeClass::Narrow
    } else if height > LARGE_CLASS_HEIGHT {
        SizeClass::Large
    } else {
        SizeClass::Standard
    };
    let small = size_class == SizeClass::Minimum;
    let toolbar_h = if small { 30 } else { 34 };
    let scroll_h = if small { 10 } else { 12 };
    let toolbar = IRect::new(0, 0, width, height.min(toolbar_h));

    let fits_beside = width - INSPECTOR_W >= MIN_WAVE_WIDTH_BESIDE_INSPECTOR
        && height - toolbar_h >= INSPECTOR_TABS_H + TALLEST_PAGE_H;
    let inspector_column = inspector_wanted && fits_beside;
    let toggle_fits = fits_beside;

    let mut l = Layout {
        size_class,
        fold_level: 0,
        menu_names: true,
        items: [IRect::default(); ITEM_COUNT],
        toolbar,
        wave: IRect::default(),
        scroll_bar: IRect::default(),
        inspector: IRect::default(),
        inspector_column,
        ruler_h: 18,
        marker_h: 14,
        lanes_h: 0,
        mixed_lane: false,
    };

    // ---- toolbar: the first fold level that fits in one row ----
    for level in 0..=5 {
        let label = level < 1;
        let names = level < 2;
        let zoom_pair = level < 3;
        let merged = level >= 5;
        let gap = if level < 4 { 10 } else { 4 };
        let mut list: Vec<Entry> = Vec::new();
        let mut add = |item: LItem, w: i32, group: i32, right: bool| {
            list.push(Entry {
                item,
                w,
                group,
                right,
            })
        };
        if label {
            add(LItem::ClipLabel, CLIP_LABEL_W, 0, false);
        }
        add(LItem::Undo, BUTTON, 1, false);
        add(LItem::Redo, BUTTON, 1, false);
        add(LItem::Cut, BUTTON, 2, false);
        add(LItem::Copy, BUTTON, 2, false);
        add(LItem::Paste, BUTTON, 2, false);
        add(LItem::Delete, BUTTON, 2, false);
        add(LItem::Split, BUTTON, 3, false);
        add(
            LItem::TrimMenu,
            if names { TRIM_NAMED_W } else { MENU_ICON_W },
            3,
            false,
        );
        if merged {
            add(LItem::EditMenu, EDIT_MENU_W, 4, false);
        } else {
            add(
                LItem::FadesMenu,
                if names { FADES_NAMED_W } else { MENU_ICON_W },
                4,
                false,
            );
            add(
                LItem::ProcessMenu,
                if names { PROCESS_NAMED_W } else { MENU_ICON_W },
                4,
                false,
            );
            add(
                LItem::TempoMenu,
                if names { TEMPO_NAMED_W } else { MENU_ICON_W },
                4,
                false,
            );
        }
        add(LItem::Play, BUTTON, 5, false);
        add(LItem::Loop, BUTTON, 5, false);
        if insert_slot {
            add(LItem::InsertSel, INSERT_SEL_W, 5, false);
        }
        if zoom_pair {
            add(LItem::ViewToggle, BUTTON, 8, true);
            add(LItem::ZoomOut, BUTTON, 6, true);
            add(LItem::ZoomIn, BUTTON, 6, true);
        } else {
            add(LItem::ZoomMenu, MENU_ICON_W, 6, true);
        }
        add(LItem::Fit, BUTTON, 6, true);
        if toggle_fits {
            add(LItem::InspectorToggle, BUTTON, 7, true);
        }

        let mut total = 2 * PAD_X;
        for (i, e) in list.iter().enumerate() {
            total += e.w
                + if i > 0 && e.group != list[i - 1].group {
                    gap
                } else {
                    2
                };
        }
        if total > width && level < 5 {
            continue;
        }

        if total > width && insert_slot {
            return compute_with(width, height, inspector_wanted, false);
        }

        l.fold_level = level;
        l.menu_names = names;
        l.items = [IRect::default(); ITEM_COUNT];
        let bh = 26.min((l.toolbar.h - 4).max(0));
        let by = (l.toolbar.h - bh) / 2;
        let mut x = PAD_X;
        for (i, e) in list.iter().enumerate() {
            if e.right {
                break;
            }
            if i > 0 {
                x += if e.group != list[i - 1].group { gap } else { 2 };
            }
            l.items[e.item as usize] = IRect::new(x, by, e.w, bh);
            x += e.w;
        }
        let mut rx = width - PAD_X;
        for i in (0..list.len()).rev() {
            if !list[i].right {
                break;
            }
            rx -= list[i].w;
            l.items[list[i].item as usize] = IRect::new(rx, by, list[i].w, bh);
            if i > 0 {
                rx -= if list[i].group != list[i - 1].group {
                    gap
                } else {
                    2
                };
            }
        }
        break;
    }

    // ---- body: the waveform first, the settings column beside it ----
    let body_top = l.toolbar.h;
    let body_h = (height - body_top).max(0);
    let wave_w = if inspector_column {
        width - INSPECTOR_W
    } else {
        width
    };
    if inspector_column {
        l.inspector = IRect::new(wave_w, body_top, INSPECTOR_W, body_h);
    }
    let sh = scroll_h.min((body_h - MIN_LANES_HEIGHT).max(0));
    l.scroll_bar = IRect::new(0, height - sh, wave_w, sh);
    l.wave = IRect::new(0, body_top, wave_w, (body_h - sh).max(0));
    l.ruler_h = if small { 14 } else { 18 };
    l.marker_h = if small { 0 } else { 14 };
    l.lanes_h = (l.wave.h - l.ruler_h - l.marker_h).max(0);
    l.mixed_lane = l.lanes_h < 80;
    l
}
