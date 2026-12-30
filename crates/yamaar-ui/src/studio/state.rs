//! `StudioState`, the whole Studio screen model, and its scroll / zoom / snap / side-panel / view-mode methods.

use super::*;

impl StudioState {
    /// The Device tab's scroll, kept inside what the `expanded` rows allow in a zone `h` high.
    pub fn device_scroll_for(&self, h: f32, expanded: &[bool]) -> f32 {
        self.device_scroll
            .clamp(0.0, crate::device::max_scroll(h, expanded))
    }

    /// The Plugins tab's chain list scroll, kept inside what `n` cards allow in a zone `h` high.
    pub fn chain_scroll_for(&self, h: f32, n: usize) -> f32 {
        self.chain_scroll
            .clamp(0.0, crate::plugins::max_chain_scroll(h, n))
    }

    /// First visible insert row of the mixer strip of track `id` whose chain has `count` inserts.
    pub fn insert_first(&self, id: i64, count: usize) -> usize {
        self.insert_scroll
            .get(&id)
            .copied()
            .unwrap_or(0)
            .min(crate::mixer::max_insert_first(count))
    }

    /// Length of pattern `id` in beats (`steps / 4`); 0 when there is no such pattern.
    pub fn pattern_beats(&self, id: i64) -> f64 {
        self.rack
            .patterns
            .iter()
            .find(|p| p.id == id)
            .map_or(0.0, |p| p.steps as f64 / 4.0)
    }

    /// Track rows that have a mixer strip, left to right: every track but Master and the pattern tracks
    /// (`MixerView`: "a pattern track has no mixer strip").
    pub fn strip_rows(&self) -> Vec<usize> {
        self.tracks
            .iter()
            .enumerate()
            .filter(|(_, t)| t.kind != RowKind::Master && !t.lane.is_pattern)
            .map(|(i, _)| i)
            .collect()
    }

    /// The Mixer Inserts Studio Mode shows after the tracks: those something is routed to or somebody changed. An Insert a track
    /// carries (an older project) is that track's strip and is not listed twice.
    pub fn studio_inserts(&self) -> Vec<i64> {
        let m = &self.inserts;
        let rack = self.rack.channels.iter().map(|c| c.insert);
        let mut v: Vec<i64> = m
            .records
            .keys()
            .copied()
            .chain(m.clip_insert.values().copied())
            .chain(rack)
            .filter(|n| *n > 0 && !m.mapped.contains_key(n))
            .collect();
        v.sort_unstable();
        v.dedup();
        v
    }

    /// Strips of the Studio Mixer left of the Master: the tracks, then the Inserts in use.
    pub fn strip_count(&self) -> usize {
        self.strip_rows().len() + self.studio_inserts().len()
    }

    /// `mixer_scroll`, kept in range for a window `vis` strips wide: never past the point where the last strip would
    /// sit left of the right edge (there is nothing to gain scrolling further, unlike the Inserts view, which always
    /// keep room to scroll beyond the last used one). 0 when everything already fits.
    pub fn mixer_scroll_clamped(&self, vis: usize) -> usize {
        self.mixer_scroll
            .min(self.strip_count().saturating_sub(vis))
    }

    /// Scrolls the Studio Mixer by the fewest strips needed to bring `row` (a `strip_rows()` index) into the `vis`-wide
    /// view, same rule as `InsertsState::reveal`: already in view, do nothing; left of it, make it the
    /// first; right of it, make it the last.
    pub fn reveal_mixer_strip(&mut self, row: usize, vis: usize) {
        let rows = self.strip_rows();
        let Some(i) = rows.iter().position(|r| *r == row) else {
            return;
        };
        let first = self.mixer_scroll_clamped(vis);
        if i < first {
            self.mixer_scroll = i;
        } else if i >= first + vis {
            self.mixer_scroll = i + 1 - vis;
        }
    }

    /// The Studio Mixer's scroll thumb in a track `track_w` px wide: (x, width) — the exact same formula as
    /// `InsertMixer::thumb` (so both thumbs are always the same size and never implemented twice),
    /// with Studio's own, unpadded extent (`strip_rows().len()`: once everything fits there is nothing beyond it to
    /// scroll into, unlike an Insert row's permanent room past the last used one).
    pub fn mixer_thumb(&self, track_w: f32, vis: usize) -> (f32, f32) {
        let extent = self.strip_count().max(vis) as f32;
        let w = (track_w * vis as f32 / extent).clamp(24.0_f32.min(track_w), track_w);
        let span = (track_w - w).max(0.0);
        let steps = self.strip_count().saturating_sub(vis).max(1) as f32;
        (span * self.mixer_scroll_clamped(vis) as f32 / steps, w)
    }

    /// The first strip for a thumb whose left edge is at `x` (the inverse of [`Self::mixer_thumb`]).
    pub fn mixer_first_for_thumb(&self, x: f32, track_w: f32, vis: usize) -> usize {
        let (_, w) = self.mixer_thumb(track_w, vis);
        let span = (track_w - w).max(1.0);
        let steps = self.strip_count().saturating_sub(vis).max(1) as f32;
        (x.clamp(0.0, span) / span * steps).round() as usize
    }

    /// `laneName`: "Volume", "Pan", "Send to <return>" or "<insert> - <parameter>".
    pub fn lane_title(&self, row: usize) -> String {
        let l = &self.tracks[row].lane;
        match l.param {
            AutoParam::Volume => "Volume".into(),
            AutoParam::Pan => "Pan".into(),
            AutoParam::Send(id) => match l.sends.iter().find(|s| s.id == id) {
                Some(s) => format!("Send to {}", self.return_name(s.return_id)),
                None => "Send".into(),
            },
            AutoParam::Effect { slot, param } => match l.inserts.get(slot) {
                Some(tag)
                    if l.effect_lanes
                        .iter()
                        .any(|e| e.slot == slot && e.param == param) =>
                {
                    let _ = tag;
                    format!(
                        "{} - {}",
                        l.insert_label(slot),
                        l.effect_param_name(slot, param)
                    )
                }
                _ => "Effect".into(),
            },
        }
    }

    /// The name of return track `id` ("return" when it is gone).
    pub fn return_name(&self, id: i64) -> String {
        self.tracks
            .iter()
            .find(|t| t.id == id)
            .map_or_else(|| "return".to_string(), |t| t.header.name.clone())
    }
}

pub struct StudioState {
    /// Live meters of the insert effects by (track id, insert index).
    pub fx_meters: std::collections::HashMap<(i64, usize), FxMeterState>,
    /// Live spectra (0..1 per band) of the insert effects that have one (the EQ), by (track id, insert index).
    pub fx_spectra: std::collections::HashMap<(i64, usize), Vec<f32>>,
    /// Live meters of the tracks by track id (Master uses `meter` below, fed from the real output).
    pub track_meters: std::collections::HashMap<i64, MeterState>,
    /// Live master output level on the 60 dB scale (0..1) per channel, its peak hold, and the clip lamp.
    pub meter: (f32, f32),
    pub meter_hold: (f32, f32),
    pub meter_clip: bool,
    pub header: HeaderState,
    pub clip_bar: ClipBarState,
    pub tracks: Vec<StudioTrack>,
    pub clips: Vec<ArrClip>,
    pub view: ArrView,
    /// The arrangement markers in the order of the song, as the project holds them (ADR-0023).
    pub markers: Vec<yamaar_model::markers::Marker>,
    /// The tempo track, automation curves, takes and MIDI knobs of the project, as it holds them.
    pub song: crate::song::SongView,
    /// A tempo change being dragged on the ruler: from which beat to which.
    pub tempo_ghost: Option<(f64, f64)>,
    /// The strip under the tracks (the curve of a control, or takes); `None` = closed. View state, not saved.
    pub strip: Option<crate::strip::Strip>,
    /// The waveforms of the takes, by asset id (set by the host as the files are read).
    pub asset_waves:
        std::sync::Arc<std::collections::HashMap<String, crate::arrangement::ClipWave>>,
    pub selected_tool: usize,
    /// Selected automation point: (track row, point index).
    pub selected_auto: Option<(usize, usize)>,
    pub browser: crate::browser::BrowserState,
    /// The Project Notes panel (open state, width, text, save state).
    pub notes: crate::notes::NotesState,
    /// The MIDI Editor's tool, grid, selection and view.
    pub piano: crate::pianoroll::PianoEdit,
    /// Audio Editor tab: waveform of the edited clip, selection, clipboard.
    pub audioed: crate::audioeditor::AudioEd,
    /// The waveforms of the project's audio clips, by clip id (set by the host as the files are read).
    pub clip_waves: std::sync::Arc<std::collections::HashMap<i64, crate::arrangement::ClipWave>>,
    /// The Sidebar page shown next to the rail (Browser or Setting; the other pages are not built yet).
    pub sidebar_page: crate::sidebar::Page,
    /// The Sidebar's Settings page (`SettingsPanel`, Sidebar flavour).
    pub settings: crate::settings::SettingsState,
    /// The Render page (form, progress and result of the last export).
    pub render: crate::render_page::RenderState,
    /// Arrangement snap (index into `SNAP_NAMES`) and the Insert length combo (index into `LENGTH_NAMES`).
    pub snap_index: usize,
    pub insert_index: usize,
    pub open_page: usize,
    /// Full / Hidden state of the bottom editor panel (see `editor_panel`).
    pub panel: crate::studio::PanelState,
    /// MIDI Editor: the lane below the grid (velocity, or one controller) and the one chosen from "+ Lane" (not saved).
    pub piano_lane: (i64, i64),
    pub piano_custom: Option<(i64, i64)>,
    /// MIDI Editor: the controller event (id) picked in the lane, for Delete (view state, not saved).
    pub piano_ctl_sel: Option<i64>,
    /// Device tab: which insert rows are expanded.
    pub device_expanded: Vec<bool>,
    /// First visible insert of a mixer strip whose chain is longer than its rows, by track id (view state, not saved).
    pub insert_scroll: std::collections::HashMap<i64, usize>,
    /// Pixels the Device tab's rows and the Plugins tab's chain cards are scrolled by (view state, not saved).
    pub device_scroll: f32,
    pub chain_scroll: f32,
    /// What the two lists last scrolled the selected insert into view for: (track id, selected insert, chain length).
    pub reveal_key: Option<(i64, usize, usize)>,
    /// Beat Station: the Channel Rack data and the first visible step column.
    pub rack: crate::rack::RackState,
    pub rack_scroll: usize,
    /// Beat Station view state (not saved): pixels the channel rows are scrolled by, and the first visible pattern chip.
    pub rack_scroll_y: f32,
    pub rack_chip_scroll: usize,
    /// Plugins tab: selected chain slot and the EQ band shown by the knobs.
    pub plugin_sel: usize,
    /// First parameter row shown by the generic parameter panel of a hosted plug-in (CP09j).
    pub hosted_scroll: usize,
    pub eq_band: usize,
    pub project_name: String,
    /// The file the open project is saved to, mirrored from the host (`StudioShell::project_path`); `None` for a
    /// project with no file yet. Lets the Projects page context menu match JUCE's `isOpen` check (the open project
    /// cannot be deleted) without doing file I/O itself.
    pub open_project_path: Option<String>,
    pub status_message: String,
    /// Channels of the open audio input (`IAudioEngine::getInputChannelNames().size()`); 0 = no input is open.
    pub input_channels: usize,
    /// The device's name for each capture channel (empty text: none); `input_channels` entries when known.
    pub input_channel_names: Vec<String>,
    /// The MIDI output ports the track menu offers (set by the host).
    pub midi_outputs: Vec<MidiPort>,
    /// The MIDI input ports the track menu offers (set by the host).
    pub midi_inputs: Vec<MidiInPort>,
    /// The recording in progress, for drawing (set by the host every frame while recording).
    pub live_rec: Option<crate::arrangement::LiveRec>,
    pub selected_track_name: String,
    pub nav: NavState,
    /// Track height zoom of the vertical bar (1 = stored heights). View state only: not saved with the project.
    pub track_zoom: f32,
    /// An older project's lane Mute / Solo is silencing clips (ADR-0032): the footer says so, Edit can clear it.
    pub lane_silence: bool,
    /// The Mixer shows every Mixer Insert (empty ones too) instead of the track strips (View menu). View state, not saved.
    pub all_inserts: bool,
    /// The MIDI Editor was opened on a Beat Station channel: with no MIDI clip selected it edits that channel of the
    /// selected pattern. View state, not saved.
    pub piano_pattern: bool,
    /// PAT: the transport loops the selected Beat Station pattern; false = it plays the song. Runtime only, not saved.
    pub pattern_mode: bool,
    /// True when this state was built from an open project (`studio_from_project`). A project-backed state is never
    /// swapped for demo content.
    pub project_backed: bool,
    /// Ids of project tracks the user removed (Delete track, or a redo of it). Only these may be removed from the
    /// project: a track that is merely absent from the UI rows is never deleted.
    pub deleted_tracks: Vec<i64>,
    /// Clips that belong to no track (Unassigned). They are carried, not drawn on the arrangement.
    pub parked_clips: Vec<ArrClip>,
    /// The file an audio clip without a track plays (for the preview) and whether it is there; the rest is in
    /// [`crate::song::SongView::unassigned`]. Filled when the project is read and when a track is deleted.
    pub unassigned_meta: std::collections::BTreeMap<i64, UnassignedMeta>,
    /// Mixer Inserts: stand-alone settings, routing, scroll and selection (see `insert_mixer`).
    pub inserts: crate::insert_mixer::InsertMixer,
    /// The pointer's last known window-space position while it is inside the window, for painting hover feedback on
    /// the chrome drawn by the "painter" layer (`header`, `toolbar`, `editorbar`, `mixer`, `tracklist`, `sidebar`, ...),
    /// which has no other way to know where the pointer is at paint time. Set by `StudioApp::mouse_move`, cleared by
    /// `StudioApp::tip_leave` (the pointer left the window: nothing in it may still look hovered). View state only,
    /// not saved with the project. See `crate::glyphs::point_hovers`, the helper every painter uses to test it.
    pub hover_pos: Option<(f32, f32)>,
    /// Index into `toolbar::ACTION_BUTTONS` (Delete / Reverse / Automation) currently held down with the pointer
    /// still over it, for the toolbar's pressed-button visual. Set by `StudioApp::mouse_down`, cleared by
    /// `StudioApp::mouse_up_at` once the press resolves (fires the action on release-inside, does nothing on
    /// release-outside) — either way nothing stays stuck pressed. View state only, not saved with the project.
    pub action_press: Option<usize>,
    /// Where the left button went down on the toolbar row while it is still held, for the pressed look of the Add,
    /// Minimize, Expand and tool buttons (they act on the press itself). Cleared by `StudioApp::mouse_up_at`. View
    /// state only, not saved with the project.
    pub toolbar_press: Option<(f32, f32)>,
    /// First Studio Mixer strip in view (an index into `strip_rows()` / `studio::mixer_strips`'s `strips`, not a
    /// track id — Studio tracks are a dense, bounded list, unlike the sparse Mixer Inserts (`inserts.first`),
    /// so this is its own, separate scroll position: ADR-0001/0004 keeps the two independent). Set by the mixer's
    /// mouse wheel, its scroll-bar thumb drag and `Self::reveal_mixer_strip`; always read through
    /// `Self::mixer_scroll_clamped`, which keeps it in range as the track list changes. View state only, not saved.
    pub mixer_scroll: usize,
}

/// What belongs to the program, not to the project: kept when another project or mode replaces the state.
pub struct SideSession {
    pub(super) browser: crate::browser::BrowserState,
    pub(super) page: crate::sidebar::Page,
    pub(super) settings: crate::settings::SettingsState,
    pub(super) render: crate::render_page::RenderState,
    pub(super) notes: crate::notes::NotesState,
}

impl StudioState {
    /// The lower strip's tab positions.
    pub fn lower_xs(&self) -> [f32; 6] {
        crate::editorbar::lower_xs()
    }

    /// Ids of the track rows.
    pub fn studio_track_ids(&self) -> Vec<i64> {
        self.tracks.iter().map(|t| t.id).collect()
    }

    /// The Mixer Insert whose effect chain the Plugins tab shows: an Insert clicked in the Mixer, until a track is selected
    /// again. An Insert a track carries (an older project) is that track's strip.
    pub fn fx_insert(&self) -> Option<i64> {
        let n = self.inserts.selected;
        let track = self.tracks.iter().any(|t| t.header.selected);
        (n > 0 && !track && !self.inserts.mapped.contains_key(&n)).then_some(n)
    }

    /// The host reports the recording in progress as (start beats, beats per peak, visible from, visible to, peaks per
    /// track id); track ids are mapped to rows. `None` = not recording.
    pub fn set_live_recording(&mut self, live: Option<(f64, f64, f64, f64, Vec<(i64, Vec<f32>)>)>) {
        let tracks = &self.tracks;
        self.live_rec = live.map(
            |(start_beats, beats_per_peak, visible_from, visible_to, peaks)| {
                crate::arrangement::LiveRec {
                    start_beats,
                    beats_per_peak,
                    visible_from,
                    visible_to,
                    peaks: peaks
                        .into_iter()
                        .filter_map(|(id, p)| {
                            tracks.iter().position(|t| t.id == id).map(|row| (row, p))
                        })
                        .collect(),
                }
            },
        );
    }

    /// Takes the Sidebar's state out (Browser, shown page, Settings) before the state is replaced.
    pub fn take_side(&mut self) -> SideSession {
        SideSession {
            browser: std::mem::take(&mut self.browser),
            page: self.sidebar_page,
            settings: std::mem::replace(
                &mut self.settings,
                crate::settings::SettingsState::new(crate::settings::Flavour::Sidebar),
            ),
            render: std::mem::replace(
                &mut self.render,
                crate::render_page::RenderState::new(&self.project_name),
            ),
            notes: std::mem::take(&mut self.notes),
        }
    }

    pub fn put_side(&mut self, s: SideSession) {
        self.browser = s.browser;
        self.sidebar_page = s.page;
        self.settings = s.settings;
        self.render = s.render;
        // the Render page's default file name follows the project now open (never a name left from the previous or the demo project)
        self.render.follow_project_name(&self.project_name);
        self.notes = s.notes;
    }

    /// Rows hidden because their folder is collapsed.
    pub fn hidden_rows(&self) -> Vec<bool> {
        self.tracks
            .iter()
            .map(|t| {
                t.studio_hidden
                    || t.parent
                        .is_some_and(|p| self.tracks.get(p).is_some_and(|f| f.lane.collapsed))
            })
            .collect()
    }

    /// Rewrites the BAR/BEAT and TIME read-outs from the playhead (960 ticks per beat is an assumption).
    pub fn refresh_position(&mut self) {
        let b = self.view.playhead_beats.max(0.0);
        let sig = self.view.sig_num.max(1) as f64;
        let _ = sig;
        self.header.position = fmt_time(b, self.view.sig_num, false);
        let clock = self.clock();
        let now = clock.bpm_at(b + 1e-9);
        self.header.bpm_now = clock.changes().then(|| format!("{now:.2}"));
        let secs = clock.seconds(b);
        let m = (secs / 60.0).floor() as i64;
        self.header.time = format!("{:02}:{:06.3}", m, secs - m as f64 * 60.0);
    }

    /// Turns the beats of the song into time.
    pub fn clock(&self) -> yamaar_model::tempo::Clock {
        if self.song.clock.changes() {
            return self.song.clock.clone();
        }
        let bpm = self.header.bpm.parse::<f64>().unwrap_or(120.0);
        yamaar_model::tempo::Clock::constant(bpm.clamp(20.0, 999.0))
    }

    /// The tempo changes as the ruler shows them (one that is being dragged at its new place).
    pub fn tempo_changes(&self) -> Vec<yamaar_core::time::TempoPoint> {
        let points = self.song.clock.points();
        let mut v: Vec<_> = points.iter().filter(|t| t.beat > 0.0).copied().collect();
        if let Some((from, to)) = self.tempo_ghost {
            if let Some(t) = v.iter_mut().find(|t| (t.beat - from).abs() < 1e-6) {
                t.beat = to;
            }
            v.sort_by(|a, b| a.beat.total_cmp(&b.beat));
        }
        v
    }

    /// How much of a clip's content lies between two beats of the song, in beats at the first tempo (`ArrClip::trim_beats` counts in
    /// them). Audio runs in seconds, so where the tempo changes that is not the distance; notes, patterns, curves and audio that
    /// follows the tempo run in beats.
    pub fn content_between(&self, c: &ArrClip, from: f64, to: f64) -> f64 {
        let in_beats = c.pattern != 0
            || !c.notes.is_empty()
            || c.audio_edit.as_ref().is_some_and(|e| e.warp_active());
        if in_beats || !self.song.clock.changes() {
            return to - from;
        }
        self.song.clock.flat(to) - self.song.clock.flat(from)
    }

    /// How long audio that starts at `start` is on the timeline. `beats` = its length at the first tempo.
    pub fn song_length(&self, start: f64, follows_tempo: bool, beats: f64) -> f64 {
        let clock = &self.song.clock;
        if follows_tempo || !clock.changes() {
            return beats;
        }
        clock.unflat(clock.flat(start) + beats) - start
    }

    /// Where the strip under the tracks is, when it is open.
    pub fn strip_rects(&self) -> Option<crate::strip::StripRects> {
        let g = nav_geometry();
        let bottom = LIST_Y + self.list_room();
        crate::strip::rects(self, (side_w(), g.hbar.x, g.arr_w), LIST_Y, bottom)
    }

    /// The height between the list top and the Master row (or the bottom); the strip takes its part from it.
    fn list_room(&self) -> f32 {
        let has_master = matches!(self.tracks.last().map(|t| t.kind), Some(RowKind::Master));
        let master_h = if has_master { MASTER_H } else { 0.0 };
        (tab_y() - 5.0 - NAV_BAR_H) - master_h - LIST_Y
    }

    /// Snap length in beats (0 = off).
    pub fn snap_beats(&self) -> f64 {
        SNAP_VALUES[self.snap_index.min(6)]
    }

    /// `MockProject::snap`: nearest grid line, or the value itself when snap is off.
    pub fn snap(&self, beats: f64) -> f64 {
        let s = self.snap_beats();
        if s <= 0.0 {
            beats
        } else {
            (beats / s).round() * s
        }
    }

    /// Keeps the clip bar's texts (count, start/end/length, snap, insert length) in step with the state.
    pub fn refresh_clip_bar(&mut self) {
        let sel: Vec<&crate::arrangement::ArrClip> =
            self.clips.iter().filter(|c| c.selected).collect();
        let sig = self.view.sig_num.max(1);
        self.clip_bar.selected_clips = sel.len();
        if sel.is_empty() {
            self.clip_bar.start = "-".into();
            self.clip_bar.end = "-".into();
            self.clip_bar.length = "-".into();
        } else {
            let min_start = sel.iter().map(|c| c.start).fold(f64::MAX, f64::min);
            let max_end = sel.iter().map(|c| c.start + c.length).fold(0.0, f64::max);
            self.clip_bar.start = fmt_time(min_start, sig, false);
            self.clip_bar.end = fmt_time(max_end, sig, false);
            self.clip_bar.length = fmt_time(max_end - min_start, sig, true);
        }
        self.clip_bar.snap = SNAP_NAMES[self.snap_index.min(6)].into();
        self.clip_bar.insert_length = LENGTH_NAMES[self.insert_index.min(6)].into();
    }

    /// Largest horizontal scroll offset (px): project extent at the current zoom minus the visible width.
    /// The timeline's extent in beats, as `MockProject::extentBeats`: 1000 bars, or the last clip plus four bars when
    /// that is further (so clips can be placed beyond bar 1000 as well).
    pub fn timeline_extent_beats(&self) -> f64 {
        let sig = f64::from(self.view.sig_num.max(1));
        self.clips.iter().fold(timeline_beats(self), |e, c| {
            e.max(c.start + c.length + 4.0 * sig)
        })
    }
    /// Width of the scrollable timeline in pixels, as `SongEditor::contentWidth` (the extent plus 240 px of room).
    pub fn content_width(&self) -> f64 {
        self.timeline_extent_beats() * self.view.ppb + 240.0
    }
    /// Largest horizontal scroll offset (px): the timeline width minus the visible arrangement width.
    pub fn max_scroll_x(&self) -> f64 {
        (self.content_width() - nav_geometry().arr_w as f64).max(0.0)
    }
    /// Zooms horizontally by `factor` around the middle of the view (the original's `setZoom`), to 6..96 px per beat.
    pub fn zoom_h(&mut self, factor: f64) {
        let arr_w = f64::from(nav_geometry().arr_w);
        let v = crate::navzoom::zoom_around_centre(
            self.view.ppb,
            self.view.scroll_x,
            arr_w,
            self.view.ppb * factor,
        );
        self.view.ppb = v.ppb;
        self.view.scroll_x = v.scroll.clamp(0.0, self.max_scroll_x());
    }
    /// Horizontal zoom in one step: `+` (in) or `-` (out) can be used at a limit only if it still changes the view.
    pub fn h_zoom_enabled(&self, zoom_in: bool) -> bool {
        if zoom_in {
            self.view.ppb < PPB_MAX - 1e-6
        } else {
            self.view.ppb > PPB_MIN + 1e-6
        }
    }
    /// Track height zoom to `new_zoom` (clamped), keeping the middle of the visible track list where it was.
    pub fn zoom_v(&mut self, new_zoom: f32) {
        let v = crate::navzoom::track_zoom_around_centre(
            f64::from(self.track_zoom),
            f64::from(self.nav.scroll_y),
            f64::from(self.visible_list_h()),
            f64::from(new_zoom),
        );
        self.track_zoom = v.zoom as f32;
        self.nav.scroll_y = (v.scroll as f32).clamp(0.0, self.max_scroll_y());
    }
    /// Track height zoom in one step, usable only while it still changes the tracks.
    pub fn v_zoom_enabled(&self, zoom_in: bool) -> bool {
        if zoom_in {
            self.track_zoom < TRACK_ZOOM_MAX - 1e-6
        } else {
            self.track_zoom > TRACK_ZOOM_MIN + 1e-6
        }
    }
    /// Height of the scrolling track list on screen (between the list top and the Master row or the bottom).
    pub fn visible_list_h(&self) -> f32 {
        let room = self.list_room();
        room - crate::strip::height(self, room)
    }
    /// On-screen height of track `i` (not hidden): its own height scaled by the track zoom. The Master row is not scaled,
    /// and a minimised track keeps its compact height.
    pub fn shown_total_h(&self, i: usize) -> f32 {
        let tr = &self.tracks[i];
        if tr.kind == RowKind::Master {
            return tr.total_h();
        }
        let base = if tr.lane.minimized {
            tr.base_h()
        } else {
            (tr.height * self.track_zoom).max(MIN_SHOWN_TRACK_H)
        };
        let lane = tr.total_h() - tr.base_h();
        base + lane * self.track_zoom
    }
    /// Length of the horizontal thumb: the visible share of the timeline, as `TimelineNavBar::thumbBounds`, never shorter
    /// than `THUMB_MIN_PX`.
    pub fn h_thumb_len(&self) -> f32 {
        let g = nav_geometry();
        let track = g.hbar.w - 2.0;
        let content = self.content_width().max(f64::from(g.arr_w)) as f32;
        if content <= g.arr_w {
            return track;
        }
        (track * g.arr_w / content).clamp(THUMB_MIN_PX.min(track), track)
    }
    /// Length of the vertical thumb: the visible share of the track list, as `TimelineNavBar::thumbBounds` (the same
    /// minimum as the horizontal thumb, since the original uses one `getMinimumScrollbarThumbSize` for both bars).
    /// The Studio demo gives 186.9 px against 186 px in the reference capture (see the regression tests).
    pub fn v_thumb_len(&self) -> f32 {
        let g = nav_geometry();
        let track = g.vbar.h - 2.0;
        let view = self.visible_list_h().max(0.0);
        let content = self.content_height().max(view);
        if content <= view {
            return track;
        }
        (track * view / content).clamp(THUMB_MIN_PX.min(track), track)
    }
    /// Height of the scrollable track list: the shown tracks above the pinned Master, as `scrollContentHeight`, plus the
    /// 60 px of room `SongEditor::contentHeight` adds (0 with no tracks).
    pub fn content_height(&self) -> f32 {
        let has_master = matches!(self.tracks.last().map(|t| t.kind), Some(RowKind::Master));
        let n = self.tracks.len() - usize::from(has_master);
        let hidden = self.hidden_rows();
        let rows: f32 = (0..n)
            .filter(|i| !hidden[*i])
            .map(|i| self.shown_total_h(i))
            .sum();
        if rows <= 0.0 {
            0.0
        } else {
            rows + 60.0
        }
    }
    /// Largest vertical scroll offset: the track list height minus the visible list height.
    pub fn max_scroll_y(&self) -> f32 {
        (self.content_height() - self.visible_list_h()).max(0.0)
    }
}

impl StudioState {
    /// Records which track ids vanished (`before` -> now) as user removals, and forgets removals that came back
    /// (an undo). Called wherever the track list is replaced by an edit.
    pub fn note_track_change(&mut self, before: &[i64]) {
        let now: Vec<i64> = self.studio_track_ids();
        for id in before {
            if *id > 0 && !now.contains(id) && !self.deleted_tracks.contains(id) {
                self.deleted_tracks.push(*id);
            }
        }
        self.deleted_tracks.retain(|id| !now.contains(id));
    }
}

/// Thumb lengths of the two navigation bars (px); derived from the scroll ranges once scrolling exists.
pub struct NavState {
    /// Vertical scroll offset of the track rows (px, 0 = top).
    pub scroll_y: f32,
}

/// The file of a clip that belongs to no track (see `StudioState::unassigned_meta`).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct UnassignedMeta {
    pub file: Option<String>,
    /// An audio clip whose asset record is gone from the project or whose file is not on disk: listed as missing, never dropped.
    pub missing: bool,
}
