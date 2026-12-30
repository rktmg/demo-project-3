//! Render window interaction (`RenderPanel`): opening and closing the window, clicks, the combo boxes, typing into its
//! text fields and scrolling. The form and its checks are `render_page::state`, geometry `render_page::layout`, painting
//! `render_page::draw`; the export itself is run by the host (`take_render_requests`).

use super::arr::{MenuItem, Popup, PopupKind};
use super::*;
use crate::render_page::draw::{format_names, rate_names, tail_names, CHANNEL_NAMES};
use crate::render_page::layout::window_rect;
use crate::render_page::{
    compute_layout, Field, RCtl, RangeKind, RenderContext, RenderRequest, RANGE_NAMES,
};
use crate::sidebar::Page;

const NAME_MAX: usize = 200;
const PATH_MAX: usize = 400;
const POSITION_MAX: usize = 16;

/// The Render window's rectangle in the current Studio window.
fn render_window() -> Rect {
    window_rect(crate::studio::vw(), crate::studio::vh())
}

impl StudioApp {
    /// Whether the Render window is on screen.
    pub fn render_open(&self) -> bool {
        self.studio.render.window_open
    }

    /// Opens the Render window (menu File > Export / Render..., the header's Render button, the rail button). It is a
    /// centred dialog over the Studio, so the sidebar keeps the page it was showing.
    pub fn show_render_page(&mut self) {
        if self.studio.sidebar_page == Page::Setting {
            self.studio.settings.cancel_capture("Cancelled.");
        }
        self.studio.render.window_open = true;
        self.studio.render.focus = None;
        self.studio.browser.search_focus = false;
        self.studio.browser.path_focus = false;
        self.studio
            .render
            .follow_project_name(&self.studio.project_name);
    }

    /// Closes the Render window. An export already running keeps running and can be watched again by reopening it.
    pub fn close_render_window(&mut self) {
        self.studio.render.window_open = false;
        self.studio.render.focus = None;
        if matches!(
            self.popup.as_ref().map(|p| p.kind),
            Some(PopupKind::RenderChoice(_))
        ) {
            self.popup = None;
        }
    }

    /// Whether a dropdown of the Render window is open (it is drawn above the window).
    pub fn render_dropdown_open(&self) -> bool {
        matches!(
            self.popup.as_ref().map(|p| p.kind),
            Some(PopupKind::RenderChoice(_))
        )
    }

    /// The Render window is modal in the Studio: while it is open nothing reaches the Studio underneath.
    pub fn render_modal(&self) -> bool {
        self.screen == Screen::Studio && self.render_open()
    }

    /// A left press while the Render window is open. A press on the window goes to its controls. A press outside it
    /// does nothing except leave the focused field: the window is closed only by its Close button or Escape.
    pub(super) fn render_window_press(&mut self, x: f32, y: f32) -> bool {
        if !hit(render_window(), x, y) {
            self.studio.render.focus = None;
            return true;
        }
        self.render_click(x, y).unwrap_or(true)
    }

    /// A key while the Render window is open. An open dropdown takes Escape (closing only itself); a focused field
    /// takes the editing keys; otherwise Escape closes the window. Every other key is consumed, so no Studio shortcut
    /// runs while the window is up.
    pub(super) fn render_window_key(&mut self, k: AppKey) -> bool {
        if self.popup.is_some() {
            if k == AppKey::Escape {
                self.popup = None;
            }
            return true;
        }
        if self.studio.render.focus.is_some() {
            return self.render_key(k).unwrap_or(true);
        }
        if k == AppKey::Escape {
            self.close_render_window();
        }
        true
    }

    /// Typed text while the Render window is open: only a focused Render field takes it.
    pub(super) fn render_window_text(&mut self, ch: char) -> bool {
        self.render_text(ch);
        true
    }

    pub(super) fn render_text_focus(&self) -> bool {
        self.render_open() && self.studio.render.focus.is_some()
    }

    /// What the form's checks need to know about the project.
    pub fn render_context(&self) -> RenderContext {
        let sel: Vec<&crate::arrangement::ArrClip> =
            self.studio.clips.iter().filter(|c| c.selected).collect();
        let selected = (!sel.is_empty()).then(|| {
            (
                sel.iter().map(|c| c.start).fold(f64::MAX, f64::min),
                sel.iter().map(|c| c.start + c.length).fold(0.0, f64::max),
            )
        });
        RenderContext {
            sig_num: self.studio.view.sig_num.max(1),
            loop_start: self.studio.view.loop_start,
            loop_end: self.studio.view.loop_end,
            selected,
        }
    }

    /// Requests for the host to carry out (start or cancel an export).
    pub fn take_render_requests(&mut self) -> Vec<RenderRequest> {
        std::mem::take(&mut self.studio.render.requests)
    }

    fn open_choice(&mut self, ctl: RCtl, r: Rect, names: Vec<String>, cur: usize) {
        let items = names
            .iter()
            .enumerate()
            .map(|(i, n)| MenuItem::new(i as u32 + 1, n))
            .collect();
        self.popup = Some(Popup::new(
            PopupKind::RenderChoice(ctl),
            r.x,
            r.bottom() + 1.0,
            r.w,
            items,
            Some(cur),
        ));
    }

    /// Left press on the Render page. `None`: not ours (the rail is handled by the caller).
    pub(super) fn render_click(&mut self, x: f32, y: f32) -> Option<bool> {
        let area = render_window();
        if !hit(area, x, y) {
            return None;
        }
        let lay = compute_layout(area, &self.studio.render);
        self.studio.render.focus = None;
        let Some((ctl, r)) = lay.control_at(x, y) else {
            return Some(true);
        };
        let running = self.studio.render.running;
        if running && ctl != RCtl::Cancel {
            return Some(true); // the form is locked while an export runs
        }
        let ctx = self.render_context();
        let st = &mut self.studio.render;
        match ctl {
            RCtl::Filename => st.focus = Some(Field::Filename),
            RCtl::Destination => st.focus = Some(Field::Destination),
            RCtl::Start if st.custom_range() => st.focus = Some(Field::Start),
            RCtl::End if st.custom_range() => st.focus = Some(Field::End),
            RCtl::Start | RCtl::End => {}
            RCtl::Format => {
                let cur = st.format;
                self.open_choice(
                    ctl,
                    r,
                    format_names().iter().map(|s| s.to_string()).collect(),
                    cur,
                );
            }
            RCtl::Rate => {
                let cur = st.rate;
                self.open_choice(ctl, r, rate_names(), cur);
            }
            RCtl::Depth => {
                let (names, cur) = (
                    st.depth_names().iter().map(|s| s.to_string()).collect(),
                    st.depth,
                );
                self.open_choice(ctl, r, names, cur);
            }
            RCtl::Channels => {
                let cur = st.mono as usize;
                self.open_choice(
                    ctl,
                    r,
                    CHANNEL_NAMES.iter().map(|s| s.to_string()).collect(),
                    cur,
                );
            }
            RCtl::Range => {
                let cur = RangeKind::ALL
                    .iter()
                    .position(|k| *k == st.range)
                    .unwrap_or(0);
                self.open_choice(
                    ctl,
                    r,
                    RANGE_NAMES.iter().map(|s| s.to_string()).collect(),
                    cur,
                );
            }
            RCtl::MaxTail if st.tail => {
                let cur = st.max_tail;
                self.open_choice(ctl, r, tail_names(), cur);
            }
            RCtl::MaxTail => {}
            RCtl::Normalise => st.normalise = !st.normalise,
            RCtl::Dither => st.toggle_dither(),
            RCtl::Tail => st.tail = !st.tail,
            RCtl::Stems => st.stems = !st.stems,
            RCtl::Browse => st.requests.push(RenderRequest::BrowseDestination),
            RCtl::Render => st.press_render(&ctx),
            RCtl::Cancel => st.press_cancel(),
            RCtl::Replace => st.answer_replace(true),
            RCtl::Keep => st.answer_replace(false),
            RCtl::Close => {
                self.close_render_window();
            }
        }
        Some(true)
    }

    pub(super) fn render_menu_action(&mut self, ctl: RCtl, id: u32) {
        let i = (id as usize).saturating_sub(1);
        let st = &mut self.studio.render;
        match ctl {
            RCtl::Format => st.set_format(i),
            RCtl::Rate => st.rate = i.min(crate::render_page::RATES.len() - 1),
            RCtl::Depth => st.set_depth(i),
            RCtl::Channels => st.mono = i == 1,
            RCtl::Range => st.range = RangeKind::ALL[i.min(RangeKind::ALL.len() - 1)],
            RCtl::MaxTail => st.max_tail = i.min(crate::render_page::MAX_TAILS.len() - 1),
            _ => {}
        }
    }

    /// Typed text into the focused field. True when the Render page used it.
    pub(super) fn render_text(&mut self, ch: char) -> bool {
        if !self.render_text_focus() {
            return false;
        }
        let max = match self.studio.render.focus {
            Some(Field::Filename) => NAME_MAX,
            Some(Field::Destination) => PATH_MAX,
            _ => POSITION_MAX,
        };
        if let Some(f) = self.studio.render.focused_field() {
            f.insert(ch, max);
        }
        true
    }

    pub(super) fn render_key(&mut self, k: AppKey) -> Option<bool> {
        if self.render_open() && self.studio.render.focus.is_none() && k == AppKey::Escape {
            self.close_render_window();
            return Some(true);
        }
        if !self.render_text_focus() {
            return None;
        }
        let st = &mut self.studio.render;
        match k {
            AppKey::Escape | AppKey::Enter => st.focus = None,
            AppKey::Char(_) | AppKey::Space => {} // printable text arrives through `text_input`
            _ => {
                let f = st.focused_field()?;
                match k {
                    AppKey::Backspace => {
                        f.backspace();
                    }
                    AppKey::Delete => {
                        f.delete();
                    }
                    AppKey::Left => f.left(),
                    AppKey::Right => f.right(),
                    AppKey::Home => f.home(),
                    AppKey::End => f.end(),
                    _ => return None,
                }
            }
        }
        Some(true)
    }

    pub(super) fn render_wheel(&mut self, x: f32, y: f32, dy: f32) -> bool {
        let lay = compute_layout(render_window(), &self.studio.render);
        if !hit(lay.body, x, y) {
            return false;
        }
        let max = lay.max_scroll();
        let st = &mut self.studio.render;
        let next = (st.scroll - dy * 38.0).clamp(0.0, max);
        let moved = next != st.scroll;
        st.scroll = next;
        moved || max > 0.0
    }
}
