//! Window geometry: viewport size, fixed row positions, side panel width, zoom limits and the navigation-bar geometry.

use super::*;

/// Design size of the original layout (logical points). It is the default viewport and the reference of the tests.
pub const WINDOW_W: f32 = 1480.0;
pub const WINDOW_H: f32 = 900.0;

/// Smallest logical viewport the Studio layout is built for. 1480 wide is what the header needs to show EVERY control
/// (transport, LCDs, master meter, export, notes). Below it the shell scales the whole UI down
/// uniformly instead of hiding or overlapping controls (see `viewport::UiLayout`).
pub const MIN_VIEWPORT: (f32, f32) = (1480.0, 720.0);

thread_local! {
    /// Logical size of the surface the Studio UI is laid out for. Set by the shell before drawing / hit-testing, on the
    /// UI thread (layout helpers are free functions, so the viewport is ambient rather than passed through each call).
    static VIEWPORT: std::cell::Cell<(f32, f32)> = const { std::cell::Cell::new((WINDOW_W, WINDOW_H)) };
}

/// Sets the logical viewport (clamped to `MIN_VIEWPORT`) used by every layout helper on this thread.
pub fn set_viewport(w: f32, h: f32) {
    let v = (w.max(MIN_VIEWPORT.0), h.max(MIN_VIEWPORT.1));
    VIEWPORT.with(|c| c.set(v));
}
/// The logical viewport of this thread (defaults to the 1480 x 900 design).
pub fn viewport() -> (f32, f32) {
    VIEWPORT.with(|c| c.get())
}
thread_local! {
    /// How much the interface is drawn smaller than the display scale and the zoom ask for, because the window is smaller
    /// than `MIN_VIEWPORT` (1 = not at all). The Dashboard, which has a layout for small windows, undoes it.
    static SHRINK: std::cell::Cell<f32> = const { std::cell::Cell::new(1.0) };
}

pub fn set_shrink(s: f32) {
    SHRINK.with(|c| {
        c.set(if s.is_finite() {
            s.clamp(0.05, 1.0)
        } else {
            1.0
        })
    });
}
pub fn shrink() -> f32 {
    SHRINK.with(|c| c.get())
}

/// Logical viewport width.
pub fn vw() -> f32 {
    viewport().0
}
/// Logical viewport height.
pub fn vh() -> f32 {
    viewport().1
}
/// Height of the lower zone: 290 at the design height, growing / shrinking at half the rate of the window, never below 260
/// (the piano roll and the Plugins editor need that much to stay usable).
///
/// Floating view: the floating editor's window (its whole height minus the tab strip and footer). Otherwise the docked
/// panel: during a Hide / Show slide the running height, else the height of its visibility state (see `body_h_for`).
pub fn lower_h() -> f32 {
    if in_floating_view() {
        return (vh() - FOOTER_H - TAB_H).max(0.0);
    }
    let p = panel_state();
    match p.anim {
        Some(a) => a.current().max(0.0),
        None => body_h_for(p),
    }
}

/// How far the lower-zone tab strip's design x positions (`LOWER_TABS`, laid out for the design's 325 px sidebar) are
/// shifted left, so that the strip starts where the live side panel ends. Docked with the design sidebar: 0. A widened
/// sidebar shifts it left by the extra width; a floating editor window (no sidebar) shows the strip from its own left
/// edge, i.e. shifted by the full design width. Drawing, clicks and tooltips all use this one value.
pub fn tab_strip_offset_x() -> f32 {
    SIDE_W - side_w()
}

/// The normal docked body height (below the tab strip; no Full, not hidden). The default is the JUCE total of
/// `LOWER_TOTAL_DEFAULT` less the tab strip, at every window height; a user-set height is stored as a TOTAL (tab strip
/// included) and converted here.
pub fn docked_normal_h() -> f32 {
    match lower_override() {
        Some(total) => (total - TAB_H).max(0.0),
        None => LOWER_TOTAL_DEFAULT - TAB_H,
    }
}

/// The docked panel's total height (tab strip included) as the user has it now, the value JUCE's `lowerHeight` holds.
pub fn lower_total_h() -> f32 {
    lower_h() + TAB_H
}

/// The Full docked body height: the editor takes the whole arrangement area, from right under the header
/// (`TOOLBAR_Y`) down to the footer, the tab strip on top of it. JUCE's `MainComponent::resized()` hides the whole
/// `songEditor` when `dockedFull` (toolbar, clip bar, ruler and track list all go with it — none of them is a
/// separate top-level component) and gives `lowerZone` all of `r` (`getLocalBounds()` less the header, the footer
/// and the side browser): the arrangement's own top edge is the header's bottom, not the track list's (`LIST_Y`),
/// which only bounds the *docked, non-Full* arrangement where the toolbar and clip bar still show above it.
pub fn full_body_h() -> f32 {
    (vh() - FOOTER_H - TAB_H - TOOLBAR_Y).max(0.0)
}

/// The size (logical) of the arrangement area that a Full floating editor's window takes.
pub fn full_editor_size() -> (f32, f32) {
    (
        (vw() - side_w()).max(200.0),
        (vh() - FOOTER_H - TOOLBAR_Y).max(TAB_H + 1.0),
    )
}

thread_local! {
    /// True while the layout is that of a floating editor window (see `FloatingView`).
    static FLOATING_VIEW: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// True while the floating editor window's layout is current.
pub fn in_floating_view() -> bool {
    FLOATING_VIEW.with(|c| c.get())
}

/// Makes the layout of a floating editor window of logical size `w` x `h` current on this thread, until dropped: the
/// editor is laid out at the window's size, without the Studio's side browser or arrangement.
#[must_use]
pub struct FloatingView {
    prev_viewport: (f32, f32),
    prev_floating: bool,
}

impl FloatingView {
    pub fn enter(w: f32, h: f32) -> FloatingView {
        let prev_viewport = viewport();
        VIEWPORT.with(|c| c.set((w.max(1.0), h.max(1.0))));
        let prev_floating = FLOATING_VIEW.with(|c| c.replace(true));
        FloatingView {
            prev_viewport,
            prev_floating,
        }
    }
}

impl Drop for FloatingView {
    fn drop(&mut self) {
        VIEWPORT.with(|c| c.set(self.prev_viewport));
        FLOATING_VIEW.with(|c| c.set(self.prev_floating));
    }
}
/// Top of the editor area below the tab strip (586 at the design size).
pub fn mixer_y() -> f32 {
    vh() - FOOTER_H - lower_h()
}
/// Height of the lower-zone tab strip in this layout: the docked panel's strip, or the floating window's own. A floating
/// editor leaves the main window with no strip (JUCE moves the whole lower zone into its window).
pub fn strip_h() -> f32 {
    if !in_floating_view() && panel_state().floating {
        0.0
    } else {
        TAB_H
    }
}
/// Top of the lower-zone tab strip (556 at the design size).
pub fn tab_y() -> f32 {
    mixer_y() - strip_h()
}

/// The clip bar rectangle (below the toolbar row).
pub fn clip_bar_rect() -> Rect {
    Rect::new(
        crate::studio::side_w(),
        BAR_Y,
        vw() - crate::studio::side_w(),
        32.0,
    )
}

/// Horizontal zoom limits and step (pixels per beat), as the original's timeline zoom.
pub const PPB_MIN: f64 = 6.0;
pub const PPB_MAX: f64 = 96.0;
pub const ZOOM_STEP: f64 = 1.25;
/// Track height zoom limits (the original's arrange::minTrackZoom / maxTrackZoom); the step is `ZOOM_STEP`.
pub const TRACK_ZOOM_MIN: f32 = 0.5;
pub const TRACK_ZOOM_MAX: f32 = 3.0;
pub const TRACK_ZOOM_STEP: f32 = 1.25;
/// Smallest horizontal thumb (px): the capture's horizontal thumb at the 1000-bar timeline is exactly this long.
pub const THUMB_MIN_PX: f32 = 30.0;
/// Shortest track shown when zoomed out (px), as the original's minShownTrackHeight.
pub const MIN_SHOWN_TRACK_H: f32 = 28.0;

/// Rectangles of the navigation bars and zoom buttons (logical px), shared by the painter and the input code.
pub struct NavGeometry {
    pub vbar: Rect,
    pub hbar: Rect,
    pub v_zoom_in: Rect,
    pub v_zoom_out: Rect,
    pub h_zoom_in: Rect,
    pub h_zoom_out: Rect,
    /// Width of the arrangement canvas (without the vertical bar).
    pub arr_w: f32,
}

pub fn nav_geometry() -> NavGeometry {
    let x0 = side_w();
    let w = vw() - x0;
    let arr_x = x0 + HEADER_W;
    let list_bottom = tab_y() - 5.0 - NAV_BAR_H;
    let vx = vw() - NAV_BAR_H;
    let v_zoom_in = Rect::new(vx, list_bottom - ZOOM_BTN_W, NAV_BAR_H, ZOOM_BTN_W);
    let v_zoom_out = Rect::new(vx, v_zoom_in.y - 1.0 - ZOOM_BTN_W, NAV_BAR_H, ZOOM_BTN_W);
    let vbar = Rect::new(vx, LIST_Y, NAV_BAR_H, v_zoom_out.y - 2.0 - LIST_Y);
    let h_zoom_in = Rect::new(vw() - ZOOM_BTN_W, list_bottom, ZOOM_BTN_W, NAV_BAR_H);
    let h_zoom_out = Rect::new(
        h_zoom_in.x - 1.0 - ZOOM_BTN_W,
        list_bottom,
        ZOOM_BTN_W,
        NAV_BAR_H,
    );
    let hbar = Rect::new(arr_x, list_bottom, h_zoom_out.x - 2.0 - arr_x, NAV_BAR_H);
    NavGeometry {
        vbar,
        hbar,
        v_zoom_in,
        v_zoom_out,
        h_zoom_in,
        h_zoom_out,
        arr_w: w - HEADER_W - NAV_BAR_H,
    }
}

pub(crate) const SIDE_W: f32 = 325.0;
/// Width of the side panel when it is collapsed to its rail (rail 44 + the 5 px gutter).
pub(crate) const SIDE_COLLAPSED_W: f32 = 49.0;

/// Smallest and largest width of the side panel the user can drag to (JUCE `browser::sanitiseWidth`: 244 .. 640).
/// The largest is also halved by the viewport, as the original's `r.getWidth() / 2`.
pub const SIDE_W_MIN: f32 = 244.0;
pub const SIDE_W_MAX: f32 = 640.0;
/// Smallest TOTAL height of the docked editor panel, tab strip included (JUCE `lowerSplitter` clamp: 140).
pub const LOWER_TOTAL_MIN: f32 = 140.0;
/// The default TOTAL height of the docked editor panel, tab strip included (JUCE `defaultLowerHeight`: 320), at every
/// window height. Its body is `LOWER_TOTAL_DEFAULT - TAB_H` (290).
pub const LOWER_TOTAL_DEFAULT: f32 = 320.0;

thread_local! {
    static SIDE_COLLAPSED: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    /// The side panel's width as the user set it with its splitter (the design width until then).
    static SIDE_WIDTH: std::cell::Cell<f32> = const { std::cell::Cell::new(SIDE_W) };
    /// The docked editor panel's TOTAL height (tab strip included) as the user set it with its splitter (`None`: default).
    static LOWER_OVERRIDE: std::cell::Cell<Option<f32>> = const { std::cell::Cell::new(None) };
}
/// Width of the side panel now: the full panel, or the rail alone when it is collapsed (`SideBrowser::setCollapsed`).
pub fn side_w() -> f32 {
    if in_floating_view() {
        0.0 // a floating editor window has no side browser
    } else if SIDE_COLLAPSED.with(|c| c.get()) {
        SIDE_COLLAPSED_W
    } else {
        side_width()
    }
}
/// The side panel's width as set by its splitter (independent of collapse / floating).
pub fn side_width() -> f32 {
    SIDE_WIDTH.with(|c| c.get())
}
/// Sets the side panel's width, clamped like JUCE's `browserSplitter` (244 .. 640, and at most half the viewport).
pub fn set_side_width(w: f32) {
    if !w.is_finite() {
        return;
    }
    let max = (vw() / 2.0).clamp(SIDE_W_MIN, SIDE_W_MAX);
    SIDE_WIDTH.with(|c| c.set(w.clamp(SIDE_W_MIN, max)));
}
/// The largest TOTAL height of the docked editor panel (JUCE `lowerSplitter`: the window height minus 240, never under 140).
pub fn lower_total_max() -> f32 {
    (vh() - 240.0).max(LOWER_TOTAL_MIN)
}
/// The docked editor panel's TOTAL height as set by its splitter, if the user set one.
pub fn lower_override() -> Option<f32> {
    LOWER_OVERRIDE.with(|c| c.get())
}
/// Sets (or with `None` clears) the docked editor panel's TOTAL height chosen with its splitter, clamped like JUCE. A
/// value that is not a finite number is ignored and the current setting kept.
pub fn set_lower_override(total: Option<f32>) {
    match total {
        None => LOWER_OVERRIDE.with(|c| c.set(None)),
        Some(v) if v.is_finite() => {
            LOWER_OVERRIDE.with(|c| c.set(Some(v.clamp(LOWER_TOTAL_MIN, lower_total_max()))))
        }
        Some(_) => {}
    }
}
pub fn side_collapsed() -> bool {
    SIDE_COLLAPSED.with(|c| c.get())
}
pub fn set_side_collapsed(v: bool) {
    SIDE_COLLAPSED.with(|c| c.set(v));
}
pub(super) const TOOLBAR_Y: f32 = 52.0;
/// `TOOLBAR_Y` for callers outside `studio` (`app`'s hit-testing): the top of the arrangement, right below the
/// header — where a Full editor's reclaimed area starts (see [`full_body_h`]).
pub fn arrangement_top() -> f32 {
    TOOLBAR_Y
}
pub(super) const BAR_Y: f32 = 88.0;
pub(super) const RULER_Y: f32 = 120.0;
pub(super) const LIST_Y: f32 = 144.0;
pub const MASTER_H: f32 = 56.0;
pub(super) const TAB_H: f32 = 30.0;

/// The lower-zone editor area (below the tab strip), in window coordinates.
/// The Audio Editor's zone: the lower zone, or the smaller size it was given (`AudioEd::zone_override`).
pub fn audio_zone_rect(st: &StudioState) -> Rect {
    let z = lower_zone_rect();
    match st.audioed.zone_override {
        Some((w, h)) => Rect::new(z.x, z.y, w.min(z.w), h.min(z.h)),
        None => z,
    }
}

pub fn lower_zone_rect() -> Rect {
    Rect::new(
        side_w(),
        mixer_y(),
        vw() - side_w(),
        vh() - FOOTER_H - mixer_y(),
    )
}

pub(super) const FOOTER_H: f32 = 24.0;

/// The title a floating editor window shows for `open_page` (JUCE `editorWindowTitle`). Test hook for the name list.
pub fn editor_window_title_for_test(open_page: usize) -> &'static str {
    crate::app::editor_window_title(open_page)
}
