//! The Audio Editor's input (the tab of the lower zone): selecting a range / caret in the waveform, the toolbar commands
//! (Undo, Redo, Cut, Copy, Paste, Delete, Trim) and the Reverse button, plus the Delete / Ctrl+A / C / X / V keys.
//! Every command changes the clip's `audio_edit` pieces and its length; each is one undo step (the arrangement's gesture).
//! The pieces arithmetic is the UI copy of `yamaar-engine::clip_edit_region` (checked against it in
//! `crates/yamaar-gui-tests/tests/audio_editor.rs`); on tempo-synced / warped clips the times are turned into assembled seconds first (`assembledAt`) and the warp markers and the downbeat follow the audio, as in the original.
use super::*;
use crate::arrangement::AudioEdit;
use crate::audioeditor::AudioEditorState;
use crate::audioeditor::{
    audio_editor_state_rects, inspector_tab_rect, overview_rect, time_at, wave_inner, wave_rect,
    zoom_rects, Gesture, GestureKind, Pop, Spectrum, SpectrumEntry, Tool, View, ViewCmd, ViewItem,
};
use crate::audiopages::{self, Ctl};
use crate::audiowave::{self, Hit};
use crate::studio::{audio_clip_index, effective_audio_edit, project_bpm};

pub use super::piano_edit::PianoKey as EditorKey;

#[derive(Clone, Copy, Debug)]
pub(super) enum AudioSelDrag {
    /// Range selection from this time.
    Select(f64),
    /// Overview drag: the time (from the left of the view) that was grabbed.
    Overview(f64),
    /// A fade handle (true = fade in).
    Fade(bool),
    /// A warp marker handle.
    Marker(usize),
    /// A slider of the inspector (its track, zone-local).
    Slider(Ctl, Rect),
}

/// What the Audio Editor asks the host for (it needs the decoded audio): the shell carries these out and answers with
/// [`StudioApp::audio_host_result`] / `set_audio_play_pos`.
#[derive(Clone, Debug, PartialEq)]
pub enum AudioRequest {
    /// Peak of what the clip plays with this edit (for Normalize).
    Normalize(i64, AudioEdit),
    /// Detect the tempo of the clip (its pieces at their own speed).
    DetectTempo(i64, AudioEdit),
    /// Play `from..to` (seconds of playing time) of the clip with this edit.
    Play {
        clip: i64,
        edit: AudioEdit,
        bpm: f64,
        from: f64,
        to: f64,
    },
    StopPlay,
}

/// The host's answer to an [`AudioRequest`].
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum AudioHostResult {
    /// Loudest sample (linear) of the clip's processed audio.
    Peak(f32),
    Tempo {
        ok: bool,
        bpm: f64,
        first_beat: f64,
        confidence: f64,
    },
}

impl StudioApp {
    fn audio_zone(&self) -> Option<Rect> {
        (self.screen == Screen::Studio && self.studio.open_page == 4)
            .then(|| crate::studio::audio_zone_rect(&self.studio))
    }

    /// True while keys go to the Audio Editor.
    pub fn audio_focused(&self) -> bool {
        self.audio_zone().is_some() && self.studio.audioed.focused && !self.text_focus()
    }

    /// The cursor to show while hovering the Audio Editor, mirroring `AudioEditorView::WaveView::mouseMove` and
    /// the `InsertSelector`/`Overview` constructors: the Insert field (when shown) always shows the
    /// vertical-resize cursor; the waveform always shows either the horizontal-resize cursor (over a fade or warp
    /// marker handle) or an I-beam (everywhere else in it, `Drag::Select`, even with no clip loaded — JUCE's own
    /// `hitTest` returns `Drag::None` then, and `mouseMove` maps that to the same I-beam as `Select`); the
    /// Overview scrub strip always shows the "drag to scrub" hand. None of this is gated on `ready` (a loaded
    /// clip): only the click/drag behaviour is, which this does not touch. `None` off all three.
    pub(super) fn audio_hover_cursor(&self, x: f32, y: f32) -> Option<crate::input::Cursor> {
        let zone = self.audio_zone()?;
        if !hit(zone, x, y) {
            return None;
        }
        let (lx, ly) = (x - zone.x, y - zone.y);
        let st = crate::studio::audio_editor_state(&self.studio);
        if st.insert_rect().is_some_and(|r| hit(r, lx, ly)) {
            return Some(crate::input::Cursor::ResizeV);
        }
        let wave = wave_rect(zone.w, zone.h, st.inspector_shown);
        if hit(wave, lx, ly) {
            return Some(match audiowave::hit_test(wave, &st, lx, ly) {
                Hit::FadeIn | Hit::FadeOut | Hit::Marker(_) => crate::input::Cursor::ResizeH,
                Hit::Select => crate::input::Cursor::IBeam,
            });
        }
        let ov = overview_rect(zone.w, zone.h, st.inspector_shown);
        if hit(ov, lx, ly) {
            return Some(crate::input::Cursor::Move);
        }
        None
    }

    /// The clip's length in seconds of playing time (for the selection).
    fn audio_len(&self) -> f64 {
        audio_clip_index(&self.studio)
            .and_then(|i| effective_audio_edit(&self.studio, &self.studio.clips[i]))
            .map_or(0.0, |e| e.output_length(project_bpm(&self.studio)))
    }

    /// A click on the settings pages (tabs, value boxes, sliders, buttons) whose left edge is at `page_w - INSPECTOR_W`.
    fn audio_inspector_click(
        &mut self,
        st: &AudioEditorState,
        lx: f32,
        ly: f32,
        page_w: f32,
    ) -> bool {
        for i in 0..6 {
            if hit(inspector_tab_rect(page_w, i), lx, ly) {
                self.studio.audioed.inspector_tab = i;
                return true;
            }
        }
        if st.ready() {
            for &ctl in audiopages::field_ctls(self.studio.audioed.inspector_tab) {
                if audiopages::value_box(ctl, page_w).is_some_and(|r| hit(r, lx, ly)) {
                    let text = match ctl {
                        Ctl::BpmField => st.edit.as_ref().map_or(String::new(), |e| {
                            if e.source_bpm > 0.0 {
                                format!("{:.2}", e.source_bpm)
                            } else {
                                String::new()
                            }
                        }),
                        _ => format!(
                            "{}",
                            (audiopages::slider_value(ctl, st) * 1000.0).round() / 1000.0
                        ),
                    };
                    self.studio.audioed.field = Some(crate::audioeditor::FieldEdit {
                        ctl,
                        text,
                        fresh: true,
                    });
                    return true;
                }
            }
            for (ctl, r) in audiopages::controls(self.studio.audioed.inspector_tab, page_w) {
                if hit(r, lx, ly) {
                    if ctl.is_slider() {
                        let v = audiopages::slider_from_x(ctl, st, r, lx);
                        self.studio.audioed.gesture = Some(Gesture {
                            kind: GestureKind::Slider(ctl),
                            value: v,
                        });
                        self.drag = Some(Drag::AudioSel(AudioSelDrag::Slider(ctl, r)));
                    } else {
                        self.audio_button(ctl);
                    }
                    return true;
                }
            }
        }
        false
    }

    pub(super) fn audio_down(&mut self, x: f32, y: f32) -> bool {
        let Some(zone) = self.audio_zone() else {
            self.studio.audioed.focused = false;
            return false;
        };
        if !hit(zone, x, y) {
            self.studio.audioed.focused = false;
            return false;
        }
        self.studio.audioed.focused = true;
        let (lx, ly) = (x - zone.x, y - zone.y);
        self.audio_finish_field(true);
        let mut st = crate::studio::audio_editor_state(&self.studio);
        // a pop-over that no longer has a place (the column took over after a resize) is gone
        if st.pop.is_some() && st.pop_rect().is_none() {
            self.studio.audioed.pop = None;
            st.pop = None;
        }
        if let Some(pop) = st.pop {
            if st.pop_rect().is_some_and(|r| hit(r, lx, ly)) {
                self.audio_pop_click(&st, lx, ly);
                return true;
            }
            // a click outside closes it; on the button that opened it that is all, on another menu it opens that one
            self.studio.audioed.pop = None;
            let anchor = match pop {
                Pop::Settings(a) | Pop::Trim(a) | Pop::View(a) => a,
            };
            let on_toolbar = audio_editor_state_rects(&st)
                .into_iter()
                .map(|(_, r)| r)
                .chain(zoom_rects(&st).into_iter().map(|(_, r)| r))
                .find(|r| hit(*r, lx, ly))
                .map(|r| ((), r));
            match on_toolbar {
                Some((_, r)) if (r.x + r.w * 0.5 - anchor).abs() < 0.5 => return true,
                Some(_) => st.pop = None,
                None => return true,
            }
        }
        if let (Some(r), Some(ci)) = (
            st.insert_rect(),
            crate::studio::audio_clip_index(&self.studio),
        ) {
            let id = self.studio.clips[ci].id;
            if hit(r, lx, ly) && id > 0 {
                self.selector_press(crate::insert_selector::Target::Clip(id), y);
                return true;
            }
        }
        for (tool, r) in audio_editor_state_rects(&st) {
            if hit(r, lx, ly) {
                self.audio_tool(tool, r.x + r.w * 0.5);
                return true;
            }
        }
        if let Some(host) = st.host().filter(|h| !h.popover) {
            if lx >= host.x0 && self.audio_inspector_click(&st, lx, ly, host.page_w()) {
                return true;
            }
        }
        let ready = st.ready();
        for (cmd, r) in zoom_rects(&st) {
            if (ready || cmd == ViewCmd::Inspector) && hit(r, lx, ly) {
                self.audio_zoom_cmd(cmd, zone, r.x + r.w * 0.5);
                return true;
            }
        }
        let wave = wave_rect(zone.w, zone.h, st.inspector_shown);
        if ready && hit(wave, lx, ly) {
            let inner = wave_inner(wave);
            let len = st.len();
            let t = time_at(inner, st.view, len, lx);
            self.studio.audioed.hover = Some(lx);
            match audiowave::hit_test(wave, &st, lx, ly) {
                Hit::FadeIn | Hit::FadeOut => {
                    let is_in = audiowave::hit_test(wave, &st, lx, ly) == Hit::FadeIn;
                    let e = st.edit.as_ref().expect("ready");
                    self.studio.audioed.gesture = Some(Gesture {
                        kind: if is_in {
                            GestureKind::FadeIn
                        } else {
                            GestureKind::FadeOut
                        },
                        value: if is_in { e.fade_in } else { e.fade_out },
                    });
                    self.drag = Some(Drag::AudioSel(AudioSelDrag::Fade(is_in)));
                }
                Hit::Marker(i) => {
                    let e = st.edit.as_ref().expect("ready");
                    self.studio.audioed.marker = Some(i);
                    self.studio.audioed.gesture = Some(Gesture {
                        kind: GestureKind::Marker(i),
                        value: e.output_at(e.warp_markers[i].0, st.bpm),
                    });
                    if !e.warp_active() {
                        self.studio.status_message =
                            "Warp markers move beats while Tempo Sync is on.".into();
                    }
                    self.drag = Some(Drag::AudioSel(AudioSelDrag::Marker(i)));
                }
                Hit::Select => {
                    self.studio.audioed.marker = None;
                    if self.shift {
                        let a = st.sel.map_or(t, |s| s.0);
                        self.studio.audioed.sel = Some((a.min(t), a.max(t)));
                        self.drag = Some(Drag::AudioSel(AudioSelDrag::Select(a)));
                    } else {
                        self.studio.audioed.sel = Some((t, t));
                        self.drag = Some(Drag::AudioSel(AudioSelDrag::Select(t)));
                    }
                }
            }
            return true;
        }
        let ov = overview_rect(zone.w, zone.h, st.inspector_shown);
        if ready && hit(ov, lx, ly) {
            let (len, view) = (self.audio_len(), st.view);
            let vis = f64::from(wave.w.max(1.0)) / view.pps;
            let total = len.max(vis);
            let t = f64::from(lx - ov.x) / f64::from(ov.w.max(1.0)) * total;
            let grab = if t >= view.scroll && t <= view.scroll + vis {
                t - view.scroll
            } else {
                vis * 0.5
            };
            let mut v = view;
            v.set_scroll(t - grab, len, wave.w);
            self.studio.audioed.view = v;
            self.drag = Some(Drag::AudioSel(AudioSelDrag::Overview(grab)));
        }
        true
    }

    /// Double click in the wave area: selects everything the clip plays.
    pub(super) fn audio_double_click(&mut self, x: f32, y: f32) -> bool {
        let Some(zone) = self.audio_zone() else {
            return false;
        };
        let st = crate::studio::audio_editor_state(&self.studio);
        let wave = wave_rect(zone.w, zone.h, st.inspector_shown);
        if st.ready() && hit(wave, x - zone.x, y - zone.y) {
            self.studio.audioed.sel = Some((0.0, st.len()));
            return true;
        }
        false
    }

    /// Pointer over the wave area (no button): the hover line and the ruler's time read-out.
    pub(super) fn audio_hover(&mut self, x: f32, y: f32) -> bool {
        let new = self.audio_zone().and_then(|zone| {
            let st = crate::studio::audio_editor_state(&self.studio);
            let wave = wave_rect(zone.w, zone.h, st.inspector_shown);
            (st.ready() && hit(wave, x - zone.x, y - zone.y)).then_some(x - zone.x)
        });
        let changed = self.studio.audioed.hover != new;
        self.studio.audioed.hover = new;
        changed
    }

    pub(super) fn audio_drag(&mut self, d: AudioSelDrag, x: f32, _y: f32) -> bool {
        let Some(zone) = self.audio_zone() else {
            return false;
        };
        let inspector = self.studio.audioed.inspector_shown;
        let wave = wave_rect(zone.w, zone.h, inspector);
        let (len, view) = (self.audio_len(), self.studio.audioed.view);
        let st = crate::studio::audio_editor_state(&self.studio);
        let bpm = st.bpm;
        match d {
            AudioSelDrag::Select(from) => {
                let t = time_at(wave_inner(wave), view, len, x - zone.x);
                self.studio.audioed.sel = Some((from.min(t), from.max(t)));
            }
            AudioSelDrag::Overview(grab) => {
                let ov = overview_rect(zone.w, zone.h, inspector);
                let total = len.max(f64::from(wave.w.max(1.0)) / view.pps);
                let t = f64::from(x - zone.x - ov.x) / f64::from(ov.w.max(1.0)) * total;
                let mut v = view;
                v.set_scroll(t - grab, len, wave.w);
                self.studio.audioed.view = v;
            }
            AudioSelDrag::Fade(is_in) => {
                let t = time_at(wave_inner(wave), view, len, x - zone.x);
                self.studio.audioed.gesture = Some(Gesture {
                    kind: if is_in {
                        GestureKind::FadeIn
                    } else {
                        GestureKind::FadeOut
                    },
                    value: (if is_in { t } else { len - t }).clamp(0.0, len),
                });
            }
            AudioSelDrag::Marker(i) => {
                if let Some(e) = st
                    .edit
                    .as_ref()
                    .filter(|e| e.warp_active() && i < e.warp_markers.len())
                {
                    let t = time_at(wave_inner(wave), view, len, x - zone.x);
                    let mut beat = t * bpm / 60.0;
                    if !self.alt {
                        beat = (beat * 4.0).round() / 4.0; // sixteenths; Alt: free
                    }
                    let m = &e.warp_markers;
                    let lo = if i > 0 { m[i - 1].1 } else { 0.0 };
                    let hi = if i + 1 < m.len() { m[i + 1].1 } else { 1.0e9 };
                    beat = beat.clamp(lo + 0.01, (hi - 0.01).max(lo + 0.01));
                    self.studio.audioed.gesture = Some(Gesture {
                        kind: GestureKind::Marker(i),
                        value: beat * 60.0 / bpm,
                    });
                }
            }
            AudioSelDrag::Slider(ctl, r) => {
                let v = audiopages::slider_from_x(ctl, &st, r, x - zone.x);
                self.studio.audioed.gesture = Some(Gesture {
                    kind: GestureKind::Slider(ctl),
                    value: v,
                });
            }
        }
        self.studio.audioed.hover = Some(x - zone.x);
        true
    }

    /// Button released: a fade handle, marker or slider drag becomes one undo step.
    pub(super) fn audio_release(&mut self, d: &AudioSelDrag) {
        let g = self.studio.audioed.gesture.take();
        let Some(g) = g else {
            return;
        };
        self.gesture = None;
        let v = g.value;
        match (d, g.kind) {
            (AudioSelDrag::Fade(true), _) => self.audio_commit_value(Ctl::FadeInLen, v),
            (AudioSelDrag::Fade(false), _) => self.audio_commit_value(Ctl::FadeOutLen, v),
            (AudioSelDrag::Marker(i), _) => {
                let i = *i;
                self.audio_commit(true, |e, bpm| {
                    if !e.warp_active() || i >= e.warp_markers.len() {
                        return false;
                    }
                    set(&mut e.warp_markers[i].1, v * bpm / 60.0)
                });
            }
            (_, GestureKind::Slider(ctl)) => self.audio_commit_value(ctl, v),
            _ => {}
        }
        let (len, w) = (self.audio_len(), self.audio_wave_width());
        self.studio.audioed.view.clamp_scroll(len, w);
    }

    /// Commits a value of an inspector control (slider released, handle dragged or a number typed): one undo step.
    fn audio_commit_value(&mut self, ctl: Ctl, v: f64) {
        let len = self.audio_len();
        match ctl {
            Ctl::FadeInLen => {
                self.audio_commit(false, |e, _| set(&mut e.fade_in, v.clamp(0.0, len)));
            }
            Ctl::FadeOutLen => {
                self.audio_commit(false, |e, _| set(&mut e.fade_out, v.clamp(0.0, len)));
            }
            Ctl::GainSlider => {
                self.audio_commit(false, |e, _| set(&mut e.gain_db, v.clamp(-60.0, 24.0)));
            }
            Ctl::PitchSlider => {
                self.audio_commit(false, |e, _| set(&mut e.pitch, v.clamp(-24.0, 24.0)));
            }
            Ctl::FadeInCurve => {
                self.audio_commit(false, |e, _| set(&mut e.fade_in_curve, v.clamp(-1.0, 1.0)));
            }
            Ctl::FadeOutCurve => {
                self.audio_commit(false, |e, _| set(&mut e.fade_out_curve, v.clamp(-1.0, 1.0)));
            }
            Ctl::BpmField => self.audio_set_source_bpm((v * 100.0).round() / 100.0),
            _ => {}
        }
    }

    /// Ends the typed value: commits it (Enter / click elsewhere) or drops it (Escape).
    pub(super) fn audio_finish_field(&mut self, commit: bool) -> bool {
        let Some(f) = self.studio.audioed.field.take() else {
            return false;
        };
        if commit {
            let st = crate::studio::audio_editor_state(&self.studio);
            match audiopages::parse_value(f.ctl, &f.text, &st) {
                Some(v) => self.audio_commit_value(f.ctl, v),
                None => self.studio.status_message = "Type a number.".into(),
            }
        }
        true
    }

    pub(super) fn audio_field_key(&mut self, k: AppKey) -> bool {
        match k {
            AppKey::Enter => {
                self.audio_finish_field(true);
            }
            AppKey::Escape => {
                self.audio_finish_field(false);
            }
            AppKey::Backspace => {
                if let Some(e) = self.studio.audioed.field.as_mut() {
                    if e.fresh {
                        e.text.clear();
                        e.fresh = false;
                    } else {
                        e.text.pop();
                    }
                }
            }
            _ => {}
        }
        true
    }

    /// Typed text for the open inspector field.
    pub(super) fn audio_field_text(&mut self, ch: char) -> bool {
        let Some(e) = self.studio.audioed.field.as_mut() else {
            return false;
        };
        if !ch.is_control() && e.text.chars().count() < 12 {
            if e.fresh {
                e.text.clear();
                e.fresh = false;
            }
            e.text.push(ch);
        }
        true
    }

    /// Opens the settings page `page` the way the original's `openSettings` does: in the column when there is one, else as a
    /// pop-over below the toolbar menu at x `anchor`.
    fn audio_open_settings(&mut self, page: usize, anchor: f32) {
        self.studio.audioed.inspector_tab = page;
        let st = crate::studio::audio_editor_state(&self.studio);
        self.studio.audioed.pop = if st.layout().inspector_column {
            None
        } else {
            Some(Pop::Settings(anchor))
        };
    }

    fn audio_tool(&mut self, t: Tool, anchor: f32) {
        match t {
            Tool::Undo => {
                self.undo();
            }
            Tool::Redo => {
                self.redo();
            }
            Tool::Cut => self.audio_copy(true),
            Tool::Copy => self.audio_copy(false),
            Tool::Paste => self.audio_paste(),
            Tool::Delete => self.audio_delete(),
            Tool::Trim => self.studio.audioed.pop = Some(Pop::Trim(anchor)),
            Tool::Knife => self.audio_knife(),
            Tool::Fades => self.audio_open_settings(2, anchor),
            Tool::Process => self.audio_open_settings(1, anchor),
            Tool::Tempo => {
                let page = if self.studio.audioed.inspector_tab == 4 {
                    4
                } else {
                    3
                };
                self.audio_open_settings(page, anchor);
            }
            Tool::Edit => {
                let page = self.studio.audioed.inspector_tab;
                self.audio_open_settings(page, anchor);
            }
            Tool::Play => self.audio_toggle_play(),
            Tool::Loop => self.studio.audioed.looping = !self.studio.audioed.looping,
        }
    }

    /// The split knife: cuts the clip at the cursor into two clips (`splitAt`).
    fn audio_knife(&mut self) {
        let Some(ci) = audio_clip_index(&self.studio) else {
            return;
        };
        let Some((at, _)) = self.studio.audioed.sel else {
            return;
        };
        let bpm = project_bpm(&self.studio);
        let (start, len) = (self.studio.clips[ci].start, self.audio_len());
        if effective_audio_edit(&self.studio, &self.studio.clips[ci]).is_none()
            || at <= 0.001
            || at >= len - 0.001
        {
            return;
        }
        let synced = (self.studio.clips[ci].audio_edit.as_ref()).is_some_and(|e| e.warp_active());
        let into = self.studio.song_length(start, synced, at * bpm / 60.0);
        if self.split_selected_at(start + into) {
            let l = self.audio_len();
            self.studio.audioed.sel = Some((at.min(l), at.min(l)));
        }
    }

    fn audio_range(&self) -> Option<(f64, f64)> {
        self.studio.audioed.sel.filter(|(a, b)| b - a >= 0.001)
    }

    /// Runs `f` on a copy of the clip's edit; a changed, non-empty result becomes the clip's edit. `length_follows`: the clip
    /// length becomes the length of the audio it plays (`editClipAudio` of the original).
    fn audio_commit(
        &mut self,
        length_follows: bool,
        f: impl FnOnce(&mut AudioEdit, f64) -> bool,
    ) -> bool {
        let Some(ci) = audio_clip_index(&self.studio) else {
            return false;
        };
        let Some(base) = effective_audio_edit(&self.studio, &self.studio.clips[ci]) else {
            self.studio.status_message = "The audio is still being read.".into();
            return false;
        };
        let bpm = project_bpm(&self.studio);
        let mut e = base.clone();
        if !f(&mut e, bpm) || e.segments.is_empty() || e == base {
            return false;
        }
        self.edit(|a| {
            let beats = e.output_length(bpm) * bpm / 60.0;
            let start = a.studio.clips[ci].start;
            let length = a.studio.song_length(start, e.warp_active(), beats);
            let c = &mut a.studio.clips[ci];
            if length_follows {
                c.length = length.max(0.0625);
            }
            if c.audio_edit.is_none() {
                // the first edit of a clip holds the part of the file the clip plays, so the clip starts at its beginning
                c.trim_beats = 0.0;
            }
            c.audio_edit = Some(e);
            true
        })
    }

    /// Region commands (cut, paste, trim, reverse ...). Times are output seconds; `f` gets the project tempo to turn them into
    /// assembled seconds (`assembledAt`), which differ on clips with tempo sync / warp markers.
    fn audio_apply(&mut self, f: impl FnOnce(&mut AudioEdit, f64) -> bool) -> bool {
        let Some(ci) = audio_clip_index(&self.studio) else {
            return false;
        };
        let Some(base) = effective_audio_edit(&self.studio, &self.studio.clips[ci]) else {
            self.studio.status_message = "The audio is still being read.".into();
            return false;
        };
        let width = self.audio_wave_width();
        let _ = &base;
        let done = self.audio_commit(true, f);
        let len = self.audio_len();
        self.studio.audioed.view.clamp_scroll(len, width);
        done
    }

    /// `MockProject::alignClipDownbeat`: moves the clip so its downbeat sits on a bar line / the Snap grid.
    fn audio_align(&mut self, ci: usize, e: &AudioEdit, to_bar: bool) {
        if e.source_bpm <= 0.0 {
            self.studio.status_message = "Set the downbeat in the Audio Editor first.".into();
            return;
        }
        let bpm = project_bpm(&self.studio);
        let c = &self.studio.clips[ci];
        let offset = (c.trim_beats * 60.0 / bpm).max(0.0);
        let down_out = e.output_at(e.downbeat, bpm);
        let into = (down_out - offset) * bpm / 60.0;
        let down_beat = c.start + self.studio.song_length(c.start, e.warp_active(), into);
        let grid = if to_bar {
            f64::from(self.studio.view.sig_num.max(1))
        } else {
            self.studio.snap_beats()
        };
        if grid <= 0.0 {
            self.studio.status_message =
                "Arrangement Snap is Off: choose a grid to align to.".into();
            return;
        }
        let mut target = (down_beat / grid).round() * grid;
        let mut new_start = c.start + (target - down_beat);
        if new_start < 0.0 {
            target += grid * (-new_start / grid).ceil();
            new_start = c.start + (target - down_beat);
        }
        if (new_start - c.start).abs() < 1.0e-9 {
            self.studio.status_message = "The downbeat is already on the grid.".into();
            return;
        }
        self.edit(|a| {
            a.studio.clips[ci].start = new_start;
            true
        });
        self.studio.status_message = if to_bar {
            "Moved the clip so its downbeat is on a bar line.".into()
        } else {
            "Moved the clip so its downbeat is on the snap grid.".into()
        };
    }

    /// A button of the inspector pages.
    fn audio_button(&mut self, ctl: Ctl) {
        let Some(ci) = audio_clip_index(&self.studio) else {
            return;
        };
        let Some(e) = effective_audio_edit(&self.studio, &self.studio.clips[ci]) else {
            return;
        };
        let (clip_id, bpm) = (self.studio.clips[ci].id, project_bpm(&self.studio));
        let cursor = self.studio.audioed.sel.map_or(0.0, |s| s.0);
        match ctl {
            Ctl::Normalize => self
                .audio_requests
                .push(AudioRequest::Normalize(clip_id, e)),
            Ctl::Reverse => self.audio_reverse(),
            Ctl::HqPitch => {
                let on = !e.hq_pitch;
                self.audio_apply(move |e, _| {
                    e.hq_pitch = on;
                    true
                });
            }
            Ctl::BpmMinus | Ctl::BpmPlus => {
                let step = if self.shift {
                    0.01
                } else if self.ctrl {
                    0.1
                } else {
                    1.0
                };
                let cur = if e.source_bpm > 0.0 {
                    e.source_bpm
                } else {
                    bpm
                };
                let v = (cur + if ctl == Ctl::BpmPlus { step } else { -step })
                    .clamp(audiopages::MIN_SOURCE_BPM, audiopages::MAX_SOURCE_BPM);
                self.audio_set_source_bpm((v * 100.0).round() / 100.0);
            }
            Ctl::Detect => {
                if !self.studio.audioed.detecting {
                    self.studio.audioed.detecting = true;
                    self.studio.status_message = format!(
                        "Detecting the tempo of \"{}\" ...",
                        self.studio.clips[ci].name
                    );
                    self.audio_requests
                        .push(AudioRequest::DetectTempo(clip_id, e));
                }
            }
            Ctl::Sync => {
                let on = !e.tempo_sync;
                if on && e.source_bpm <= 0.0 {
                    self.studio.status_message =
                        "Detect or type the source tempo first, then turn Tempo Sync on.".into();
                } else {
                    self.audio_commit(true, |e, _| set(&mut e.tempo_sync, on));
                    self.studio.status_message = if on {
                        "Tempo Sync on: the clip follows the project tempo (pitch kept).".into()
                    } else {
                        "Tempo Sync off: the clip plays at its own speed.".into()
                    };
                }
            }
            Ctl::Downbeat => {
                self.audio_commit(false, |e, bpm| {
                    let at = e.assembled_at(cursor, bpm);
                    set(&mut e.downbeat, at)
                });
                self.studio.status_message = "Downbeat set at the cursor.".into();
            }
            Ctl::AlignBar | Ctl::AlignGrid => self.audio_align(ci, &e, ctl == Ctl::AlignBar),
            Ctl::MarkerPrev | Ctl::MarkerNext => self.audio_select_marker(ctl == Ctl::MarkerNext),
            Ctl::MarkerAdd => {
                let added = self.audio_commit(false, |e, bpm| {
                    let src = e.assembled_at(cursor, bpm);
                    if src <= 0.001 || src >= e.length() - 0.001 {
                        return false;
                    }
                    if e.warp_markers.iter().any(|m| (m.0 - src).abs() < 0.005) {
                        return false;
                    }
                    let beat = e.beat_at_assembled(src);
                    e.warp_markers.push((src, beat));
                    e.warp_markers.sort_by(|a, b| a.0.total_cmp(&b.0));
                    true
                });
                if added {
                    self.studio.status_message =
                        "Warp marker added at the cursor. Drag its handle (bottom) to move that beat."
                            .into();
                    if let Some(e) = effective_audio_edit(&self.studio, &self.studio.clips[ci]) {
                        self.studio.audioed.marker = (0..e.warp_markers.len()).find(|&i| {
                            (e.output_at(e.warp_markers[i].0, bpm) - cursor).abs() < 0.01
                        });
                    }
                }
            }
            Ctl::MarkerRemove => match self.studio.audioed.marker {
                Some(i) if i < e.warp_markers.len() => {
                    if self.audio_commit(true, |e, _| {
                        e.warp_markers.remove(i);
                        true
                    }) {
                        self.studio.audioed.marker = None;
                        self.studio.status_message = "Warp marker removed.".into();
                    }
                }
                _ => {
                    self.studio.status_message = "Click a warp marker's handle first.".into();
                }
            },
            Ctl::MarkerSnap => {
                let moved = self.audio_commit(true, |e, _| {
                    if e.warp_markers.is_empty() {
                        return false;
                    }
                    let mut last = 0.0f64;
                    for m in &mut e.warp_markers {
                        m.1 = (last + 1.0).max(m.1.round());
                        last = m.1;
                    }
                    true
                });
                if moved {
                    self.studio.status_message = "Warp markers moved to the nearest beats.".into();
                }
            }
            _ => {}
        }
    }

    /// `setSourceBpm`: the audio's own tempo (the old markers belong to the old tempo).
    fn audio_set_source_bpm(&mut self, v: f64) {
        let follows = audio_clip_index(&self.studio)
            .and_then(|i| effective_audio_edit(&self.studio, &self.studio.clips[i]))
            .is_some_and(|e| e.tempo_sync);
        if self.audio_commit(follows, |e, _| {
            if (e.source_bpm - v).abs() < 1.0e-6 {
                return false;
            }
            e.source_bpm = v;
            e.warp_markers.clear();
            true
        }) {
            self.studio.status_message = format!("Source tempo {v:.2} BPM.");
        }
    }

    /// `selectMarker`: moves the cursor to the marker and scrolls it into view.
    fn audio_select_marker(&mut self, next: bool) {
        let Some(e) = audio_clip_index(&self.studio)
            .and_then(|i| effective_audio_edit(&self.studio, &self.studio.clips[i]))
        else {
            return;
        };
        let n = e.warp_markers.len();
        if n == 0 {
            return;
        }
        let i = match (self.studio.audioed.marker.filter(|&m| m < n), next) {
            (Some(m), true) => (m + 1).min(n - 1),
            (Some(m), false) => m.saturating_sub(1),
            (None, true) => 0,
            (None, false) => n - 1,
        };
        let bpm = project_bpm(&self.studio);
        let len = self.audio_len();
        let t = e.output_at(e.warp_markers[i].0, bpm).clamp(0.0, len);
        self.studio.audioed.marker = Some(i);
        self.studio.audioed.sel = Some((t, t));
        let width = self.audio_wave_width();
        let v = self.studio.audioed.view;
        let visible = f64::from(width) / v.pps;
        if t < v.scroll || t > v.scroll + visible {
            self.studio
                .audioed
                .view
                .set_scroll(t - visible * 0.5, len, width);
        }
    }

    /// Play / stop the clip's audio from the selection (or the cursor to the end).
    fn audio_toggle_play(&mut self) {
        if self.studio.audioed.playing.is_some() {
            self.studio.audioed.playing = None;
            self.audio_requests.push(AudioRequest::StopPlay);
            return;
        }
        let Some(ci) = audio_clip_index(&self.studio) else {
            return;
        };
        let Some(edit) = effective_audio_edit(&self.studio, &self.studio.clips[ci]) else {
            return;
        };
        let bpm = project_bpm(&self.studio);
        let len = edit.output_length(bpm);
        let (from, to) = match self.audio_range() {
            Some((a, b)) => (a, b),
            None => (self.studio.audioed.sel.map_or(0.0, |s| s.0), len),
        };
        let from = if from >= len - 0.01 { 0.0 } else { from };
        if to - from < 0.01 {
            return;
        }
        let clip = self.studio.clips[ci].id;
        self.studio.audioed.playing = Some((from, to, from));
        self.audio_requests.push(AudioRequest::Play {
            clip,
            edit,
            bpm,
            from,
            to,
        });
    }

    /// The host's answer to a request (the clip it was for must still be the one shown).
    pub fn audio_host_result(&mut self, clip: i64, r: AudioHostResult) {
        let shown = audio_clip_index(&self.studio).map(|i| self.studio.clips[i].id);
        match r {
            AudioHostResult::Tempo { .. } => self.studio.audioed.detecting = false,
            AudioHostResult::Peak(_) => {}
        }
        if shown != Some(clip) {
            return;
        }
        match r {
            AudioHostResult::Peak(peak) => {
                if peak <= 1.0e-6 {
                    self.studio.status_message = "The clip is silent: nothing to normalize.".into();
                    return;
                }
                let target = audiopages::NORMALIZE_TARGET_DB;
                let mut gain = 0.0;
                if self.audio_commit(false, |e, _| {
                    gain = (e.gain_db + target - 20.0 * f64::from(peak).log10())
                        .clamp(audiopages::MIN_GAIN_DB, audiopages::MAX_GAIN_DB);
                    set(&mut e.gain_db, gain)
                }) {
                    self.studio.status_message =
                        format!("Normalized: gain {gain:.2} dB (peak {target:.1} dB).");
                }
            }
            AudioHostResult::Tempo {
                ok,
                bpm,
                first_beat,
                confidence,
            } => {
                if !ok {
                    self.studio.status_message = "No clear tempo found (the audio needs a few seconds with a steady beat). Type the source BPM instead.".into();
                    return;
                }
                let follows = audio_clip_index(&self.studio)
                    .and_then(|i| effective_audio_edit(&self.studio, &self.studio.clips[i]))
                    .is_some_and(|e| e.tempo_sync);
                self.audio_commit(follows, |e, _| {
                    e.source_bpm = bpm;
                    e.downbeat = first_beat;
                    e.warp_markers.clear();
                    true
                });
                self.studio.status_message =
                    format!("Detected {bpm:.2} BPM (confidence {confidence:.1}).");
            }
        }
    }

    /// The host's progress of the clip playing from the editor: seconds of playing time, `None` when it ended.
    pub fn set_audio_play_pos(&mut self, pos: Option<f64>) {
        let ed = &mut self.studio.audioed;
        match (pos, ed.playing) {
            (Some(p), Some((a, b, _))) => ed.playing = Some((a, b, p)),
            (None, _) => ed.playing = None,
            _ => {}
        }
    }

    /// The spectrum the Spectral view needs: (clip id, its edit, project tempo), when it is on and out of date.
    pub fn audio_spectrum_wanted(&self) -> Option<(i64, AudioEdit, f64)> {
        let ed = &self.studio.audioed;
        if !ed.spectral || ed.spectrum_busy || self.audio_zone().is_none() {
            return None;
        }
        let ci = audio_clip_index(&self.studio)?;
        let clip = &self.studio.clips[ci];
        let edit = effective_audio_edit(&self.studio, clip)?;
        let bpm = project_bpm(&self.studio);
        let fresh = ed
            .spectrum
            .as_ref()
            .is_some_and(|s| s.clip == clip.id && s.edit == edit && (s.bpm - bpm).abs() < 1e-9);
        (!fresh && !edit.segments.is_empty()).then_some((clip.id, edit, bpm))
    }

    /// The host started making the spectrum.
    pub fn audio_spectrum_started(&mut self) {
        self.studio.audioed.spectrum_busy = true;
    }

    /// The host made the spectrum of clip `clip` for `edit` at `bpm` (`None`: it could not).
    pub fn set_audio_spectrum(
        &mut self,
        clip: i64,
        edit: AudioEdit,
        bpm: f64,
        data: Option<Spectrum>,
    ) {
        let ed = &mut self.studio.audioed;
        ed.spectrum_busy = false;
        ed.spectrum = data.map(|d| SpectrumEntry {
            clip,
            edit,
            bpm,
            data: std::sync::Arc::new(d),
        });
    }

    fn audio_delete(&mut self) {
        let Some((a, b)) = self.audio_range() else {
            return;
        };
        if self.audio_apply(|e, bpm| {
            let (x, y) = (e.assembled_at(a, bpm), e.assembled_at(b, bpm));
            e.remove_range(x, y);
            true
        }) {
            self.studio.audioed.sel = Some((a, a));
        }
    }

    /// A click inside the open pop-over (Trim actions, View menu rows, settings pages).
    fn audio_pop_click(&mut self, st: &AudioEditorState, lx: f32, ly: f32) {
        match st.pop {
            Some(Pop::Settings(_)) => {
                if let Some(h) = st.host() {
                    self.audio_inspector_click(st, lx, ly, h.page_w());
                }
            }
            Some(Pop::Trim(_)) => {
                let Some(b) = st.trim_buttons() else {
                    return;
                };
                let range = st.ready() && st.has_range();
                if let Some(i) = b.iter().position(|r| hit(*r, lx, ly)) {
                    match i {
                        0 if st.ready() => self.audio_trim_start(),
                        1 if st.ready() => self.audio_trim_end(),
                        2 if range => self.audio_trim(),
                        3 if range => self.audio_new_clip(),
                        _ => {}
                    }
                }
            }
            Some(Pop::View(_)) => {
                let Some((it, _)) = st.view_items().into_iter().find(|(_, r)| hit(*r, lx, ly))
                else {
                    return;
                };
                let zone = crate::studio::audio_zone_rect(&self.studio);
                match it {
                    ViewItem::ZoomIn => self.audio_zoom_cmd(ViewCmd::ZoomIn, zone, 0.0),
                    ViewItem::ZoomOut => self.audio_zoom_cmd(ViewCmd::ZoomOut, zone, 0.0),
                    ViewItem::Whole => self.audio_zoom_cmd(ViewCmd::Fit, zone, 0.0),
                    ViewItem::Waveform => self.studio.audioed.spectral = false,
                    ViewItem::Spectral => self.studio.audioed.spectral = true,
                }
                self.studio.audioed.pop = None;
            }
            None => {}
        }
    }

    /// `audioTrimStart`: removes the audio before the cursor.
    fn audio_trim_start(&mut self) {
        let at = self.studio.audioed.sel.map_or(0.0, |s| s.0);
        if self.audio_apply(|e, bpm| {
            let a = e.assembled_at(at, bpm);
            if a <= 0.001 {
                return false;
            }
            e.remove_range(0.0, a);
            true
        }) {
            self.studio.audioed.sel = Some((0.0, 0.0));
            self.studio.status_message = "Trimmed the start of the audio.".into();
        }
    }

    /// `audioTrimEnd`: removes the audio after the cursor.
    fn audio_trim_end(&mut self) {
        let at = self.studio.audioed.sel.map_or(0.0, |s| s.0);
        if self.audio_apply(|e, bpm| {
            let a = e.assembled_at(at, bpm);
            let len = e.length();
            if a >= len - 0.001 {
                return false;
            }
            e.remove_range(a, len);
            true
        }) {
            self.studio.status_message = "Trimmed the end of the audio.".into();
        }
    }

    /// `audioNewClipFromRegion`: a new clip with the selected region, placed on the same track after its last clip (at the
    /// next bar line), and selected.
    fn audio_new_clip(&mut self) {
        let Some((a, b)) = self.audio_range() else {
            return;
        };
        let Some(ci) = audio_clip_index(&self.studio) else {
            return;
        };
        let Some(base) = effective_audio_edit(&self.studio, &self.studio.clips[ci]) else {
            return;
        };
        let bpm = project_bpm(&self.studio);
        let mut e = base;
        let (x, y) = (e.assembled_at(a, bpm), e.assembled_at(b, bpm));
        e.crop_to(x, y);
        if e.segments.is_empty() {
            return;
        }
        let src = self.studio.clips[ci].clone();
        let after = self
            .studio
            .clips
            .iter()
            .filter(|c| c.row == src.row)
            .fold(0.0f64, |m, c| m.max(c.start + c.length));
        let sig = f64::from(self.studio.view.sig_num.max(1));
        let start = (after / sig - 1.0e-9).ceil() * sig;
        let mut n = src.clone();
        n.id = self.next_clip_id();
        n.origin = src.id;
        n.trim_beats = 0.0;
        n.start = start;
        let beats = e.output_length(bpm) * bpm / 60.0;
        let length = self.studio.song_length(start, e.warp_active(), beats);
        n.length = length.max(0.0625);
        n.name = format!("{} (region)", src.name);
        n.selected = true;
        n.audio_edit = Some(e);
        if self.edit(|app| {
            for c in &mut app.studio.clips {
                c.selected = false;
            }
            app.studio.clips.push(n);
            true
        }) {
            self.studio.status_message =
                "New clip from the selected region, placed after the last clip of the track."
                    .into();
        }
    }

    fn audio_trim(&mut self) {
        let Some((a, b)) = self.audio_range() else {
            return;
        };
        if self.audio_apply(|e, bpm| {
            let (x, y) = (e.assembled_at(a, bpm), e.assembled_at(b, bpm));
            e.crop_to(x, y);
            true
        }) {
            self.studio.audioed.sel = Some((0.0, 0.0));
        }
    }

    fn audio_copy(&mut self, cut: bool) {
        let Some((a, b)) = self.audio_range() else {
            return;
        };
        let Some(ci) = audio_clip_index(&self.studio) else {
            return;
        };
        let Some(e) = effective_audio_edit(&self.studio, &self.studio.clips[ci]) else {
            return;
        };
        let bpm = project_bpm(&self.studio);
        let pieces = e.copy_range(e.assembled_at(a, bpm), e.assembled_at(b, bpm));
        if pieces.is_empty() {
            return;
        }
        self.studio.audioed.clipboard = pieces;
        self.studio.audioed.clipboard_file = self
            .studio
            .audioed
            .wave
            .as_ref()
            .map(|(_, w)| w.peaks.clone());
        if cut {
            self.audio_delete();
        }
    }

    fn audio_paste(&mut self) {
        let pieces = self.studio.audioed.clipboard.clone();
        if pieces.is_empty() {
            return;
        }
        let same = self
            .studio
            .audioed
            .clipboard_file
            .as_ref()
            .zip(self.studio.audioed.wave.as_ref())
            .is_some_and(|(a, (_, w))| std::sync::Arc::ptr_eq(a, &w.peaks));
        if !same {
            self.studio.status_message =
                "Audio can be pasted into clips of the same audio file.".into();
            return;
        }
        let at = self.studio.audioed.sel.map_or(0.0, |s| s.0);
        let add: f64 = pieces.iter().map(|s| (s.1 - s.0).max(0.0)).sum();
        let mut asm_at = at;
        if self.audio_apply(|e, bpm| {
            asm_at = e.assembled_at(at, bpm);
            e.insert_segments(asm_at, &pieces);
            true
        }) {
            // the pasted audio is selected (in output seconds, so also on warped clips)
            let bpm = project_bpm(&self.studio);
            let end = audio_clip_index(&self.studio)
                .and_then(|i| effective_audio_edit(&self.studio, &self.studio.clips[i]))
                .map_or(at + add, |e| e.output_at(asm_at + add, bpm));
            self.studio.audioed.sel = Some((at, end));
        }
    }

    fn audio_reverse(&mut self) {
        let on = audio_clip_index(&self.studio)
            .and_then(|i| effective_audio_edit(&self.studio, &self.studio.clips[i]))
            .is_some_and(|e| !e.reverse);
        self.audio_apply(|e, _| {
            e.set_reverse(on);
            true
        });
    }

    /// Reverses clip `ci`'s audio in place: the same real, non-destructive segment-reversal (`AudioEdit::set_reverse`)
    /// the Audio Editor's own Reverse button applies, committed as one undo step. Unlike `audio_reverse`, this does not
    /// require the clip to be the one open in the Audio Editor — used by the toolbar's "Reverse Selected Clip" (see
    /// `StudioApp::reverse_selected`), which can act on a clip without the Audio Editor ever having been opened on it,
    /// once its waveform (and so its real duration) is known.
    pub(super) fn commit_audio_reverse(&mut self, ci: usize) -> bool {
        let Some(clip) = self.studio.clips.get(ci) else {
            return false;
        };
        let bpm = project_bpm(&self.studio);
        // what the clip plays is reversed, not the parts of the file its edges hide
        let base = match &clip.audio_edit {
            Some(_) => clip.tight_audio_edit(bpm),
            None => match effective_audio_edit(&self.studio, clip) {
                Some(e) => e,
                None => return false,
            },
        };
        let mut e = base.clone();
        e.set_reverse(!base.reverse);
        if e == base {
            return false;
        }
        let beats = e.output_length(bpm) * bpm / 60.0;
        let length = self.studio.song_length(clip.start, e.warp_active(), beats);
        let new_len = length.max(0.0625);
        self.edit(move |a| {
            let c = &mut a.studio.clips[ci];
            c.length = new_len;
            c.trim_beats = 0.0;
            c.audio_edit = Some(e.clone());
            true
        })
    }

    /// A key while the Audio Editor has the keyboard. Returns true when it was used.
    pub fn audio_key(&mut self, k: EditorKey, shift: bool, cmd: bool) -> bool {
        if !self.audio_focused() {
            return false;
        }
        let edits = match k {
            EditorKey::Delete => true,
            EditorKey::Char('x' | 'v') => cmd,
            _ => false,
        };
        if edits && self.edit_blocked() {
            return true;
        }
        match k {
            EditorKey::Delete => self.audio_delete(),
            EditorKey::Char('a') if cmd && !shift => {
                let len = self.audio_len();
                self.studio.audioed.sel = Some((0.0, len));
            }
            EditorKey::Char('c') if cmd => self.audio_copy(false),
            EditorKey::Char('x') if cmd => self.audio_copy(true),
            EditorKey::Char('v') if cmd => self.audio_paste(),
            _ => return false,
        }
        true
    }
}

impl StudioApp {
    /// Project id of the clip the Audio Editor edits, when it is waiting for its waveform (the host decodes the file).
    /// Also wants the wave of a clip the toolbar's "Reverse Selected Clip" is waiting on (`audioed.pending_reverse`),
    /// even while the Audio Editor is not the open page, so the reverse can be applied once it arrives.
    pub fn audio_wave_wanted(&self) -> Option<i64> {
        if let Some(id) = self.studio.audioed.pending_reverse {
            if self.wave_wanted_for(id) {
                return Some(id);
            }
        }
        if self.screen != Screen::Studio || self.studio.open_page != 4 {
            return None;
        }
        let c = &self.studio.clips[audio_clip_index(&self.studio)?];
        self.wave_wanted_for(c.id).then_some(c.id)
    }

    /// Whether clip `id`'s waveform still needs to be requested from the host (not already cached, and decoding it
    /// has not already failed).
    fn wave_wanted_for(&self, id: i64) -> bool {
        let have = self
            .studio
            .audioed
            .wave
            .as_ref()
            .is_some_and(|(wid, _)| *wid == id);
        let failed =
            self.studio.audioed.note_clip == id && !self.studio.audioed.wave_note.is_empty();
        id != 0 && !have && !failed
    }

    /// Width in pixels of the wave area (for the view maths).
    fn audio_wave_width(&self) -> f32 {
        let z = crate::studio::audio_zone_rect(&self.studio);
        wave_rect(z.w, z.h, self.studio.audioed.inspector_shown).w
    }

    fn audio_zoom_cmd(&mut self, cmd: ViewCmd, zone: Rect, anchor: f32) {
        let wave = wave_rect(zone.w, zone.h, self.studio.audioed.inspector_shown);
        let (len, v) = (self.audio_len(), self.studio.audioed.view);
        let mut nv = v;
        let centre = v.scroll + f64::from(wave.w) * 0.5 / v.pps;
        match cmd {
            ViewCmd::ZoomOut => nv.set_zoom(v.pps * 0.8, centre, len, wave.w),
            ViewCmd::ZoomIn => nv.set_zoom(v.pps * 1.25, centre, len, wave.w),
            ViewCmd::Fit => nv = View::fit(len, wave.w),
            ViewCmd::Spectral => {
                self.studio.audioed.spectral = !self.studio.audioed.spectral;
                return;
            }
            ViewCmd::Menu => {
                self.studio.audioed.pop = Some(Pop::View(anchor));
                return;
            }
            ViewCmd::Inspector => {
                self.studio.audioed.inspector_shown = !self.studio.audioed.inspector_shown;
                let (len, w) = (self.audio_len(), self.audio_wave_width());
                self.studio.audioed.view.clamp_scroll(len, w);
                return;
            }
        }
        self.studio.audioed.view = nv;
    }

    /// Mouse wheel over the Audio Editor: Ctrl/Cmd zooms around the pointer, otherwise it scrolls. True when it was used.
    pub(super) fn audio_wheel(&mut self, x: f32, y: f32, dx: f32, dy: f32) -> bool {
        let Some(zone) = self.audio_zone() else {
            return false;
        };
        let st = crate::studio::audio_editor_state(&self.studio);
        if let (Some(r), Some(ci)) = (
            st.insert_rect(),
            crate::studio::audio_clip_index(&self.studio),
        ) {
            let id = self.studio.clips[ci].id;
            if hit(r, x - zone.x, y - zone.y) && id > 0 {
                return self.selector_wheel(crate::insert_selector::Target::Clip(id), dy);
            }
        }
        if !hit(zone, x, y) || st.edit.is_none() || st.wave.is_none() {
            return false;
        }
        let wave = wave_rect(zone.w, zone.h, st.inspector_shown);
        let (len, v) = (self.audio_len(), st.view);
        let mut nv = v;
        // `dy` is positive for down; the original's deltaY is positive for up
        if self.ctrl {
            let anchor = v.scroll + f64::from(x - zone.x - wave.x) / v.pps;
            nv.set_zoom(
                v.pps * if dy < 0.0 { 1.25 } else { 0.8 },
                anchor,
                len,
                wave.w,
            );
        } else {
            let d = if dx.abs() > 0.0 { -dx } else { -dy };
            nv.set_scroll(v.scroll - f64::from(d) * 300.0 / v.pps, len, wave.w);
        }
        self.studio.audioed.view = nv;
        nv != v
    }

    /// The host decoded the file of clip `id` (or could not).
    pub fn set_audio_wave(&mut self, id: i64, res: Result<crate::audioeditor::FileWave, String>) {
        let width = self.audio_wave_width();
        let pending_reverse = self.studio.audioed.pending_reverse == Some(id);
        let ed = &mut self.studio.audioed;
        ed.sel = None;
        match res {
            Ok(w) => {
                ed.wave = Some((id, w));
                ed.wave_note.clear();
                // `fitToWidth` for the new clip
                let len = self.audio_len();
                self.studio.audioed.view = View::fit(len, width);
                // the toolbar's "Reverse Selected Clip" was waiting on this very wave to know the clip's real
                // duration; apply the reverse it asked for now that `effective_audio_edit` can resolve it
                if pending_reverse {
                    self.studio.audioed.pending_reverse = None;
                    if let Some(ci) = self.studio.clips.iter().position(|c| c.id == id) {
                        self.commit_audio_reverse(ci);
                    }
                }
            }
            Err(e) => {
                ed.wave = None;
                ed.wave_note = e;
                ed.note_clip = id;
                self.studio.audioed.pending_reverse = None;
            }
        }
    }
}

/// Sets `*slot` to `v`; true when that changed it.
fn set<T: PartialEq>(slot: &mut T, v: T) -> bool {
    if *slot == v {
        return false;
    }
    *slot = v;
    true
}
