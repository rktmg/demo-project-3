//! Undo / redo: the `Mix` snapshot of the editable state, gesture grouping and the saved flag.

use super::*;
use yamaar_edit::manager::{derive, ProjectCommand, ProjectManager};
use yamaar_model::Project;

/// The project a view shows, as it was when the view last read or wrote it. It shares the memory of the manager's project, so it
/// costs a few pointers; the view's changes are the difference between this and what the view writes.
pub(super) struct Shown {
    epoch: u64,
    /// The manager's revision this is; `None` when the manager went on without the view.
    revision: Option<u64>,
    project: Project,
}

impl Shown {
    fn now(m: &ProjectManager) -> Shown {
        Shown {
            epoch: m.epoch(),
            revision: Some(m.revision()),
            project: m.project().clone(),
        }
    }

    /// Whether `cmds` turn this project into `work`: the derivation leaves nothing out (checked in debug builds). A change the
    /// manager is going to refuse proves nothing.
    fn gives(&self, cmds: &[ProjectCommand], work: &Project) -> bool {
        let mut p = self.project.clone();
        derive::replay(&mut p, cmds).is_err() || p == *work
    }

    /// After a write: when the manager's project is what the view shows, its memory is taken over.
    fn shared_with(self, m: &ProjectManager) -> Shown {
        if self.revision == Some(m.revision()) {
            return self;
        }
        if self.project == *m.project() {
            return Shown::now(m);
        }
        Shown {
            revision: None,
            ..self
        }
    }
}

pub(super) type TrackSig = (
    i64,
    String,
    bool,
    bool,
    bool,
    u32,
    u32,
    (u8, u8, u8),
    Option<usize>,
    u32,
    String,
);
pub(super) type ClipSig = (
    i64,
    usize,
    f64,
    f64,
    String,
    u64,
    usize,
    Option<AudioEdit>,
    Vec<(i64, i64, i64, u64, i64)>,
);

/// What undo remembers: per-track (mute, solo, armed, volume, pan) and the clips.
#[derive(Clone)]
pub(crate) struct Mix {
    pub(super) tracks: Vec<crate::studio::StudioTrack>,
    pub(super) clips: Vec<crate::arrangement::ArrClip>,
    pub(super) rack: crate::rack::RackState,
    /// Mixer Inserts: stand-alone settings and clip routing (the scroll and the selection are view state).
    pub(super) inserts: (
        std::collections::BTreeMap<i64, crate::insert_mixer::InsertUi>,
        std::collections::BTreeMap<i64, i64>,
    ),
    /// The clips that belong to no track.
    pub(super) parked: Vec<crate::arrangement::ArrClip>,
}

impl Mix {
    /// A rough estimate of the memory this snapshot holds (it clones the tracks, clips and rack).
    pub(super) fn approx_bytes(&self) -> usize {
        use std::mem::size_of;
        let rows = self.tracks.len();
        let clips = self.clips.len() + self.parked.len();
        rows * (size_of::<crate::studio::StudioTrack>() + 1024)
            + clips * size_of::<crate::arrangement::ArrClip>()
            + 16 * 1024
    }

    /// The name of a frozen track whose clips or inserts differ between `self` and `now`.
    pub(super) fn frozen_edit(&self, now: &Mix) -> Option<String> {
        let key = |m: &Mix, id: i64| {
            let mut v: Vec<String> = m
                .clips
                .iter()
                .chain(m.parked.iter())
                .filter(|c| m.tracks.get(c.row).is_some_and(|t| t.id == id))
                .map(|c| {
                    format!(
                        "{}|{}|{}|{}|{:?}",
                        c.id,
                        c.start,
                        c.length,
                        c.name,
                        c.notes.len()
                    )
                })
                .collect();
            v.sort();
            let t = m.tracks.iter().find(|t| t.id == id);
            let fx = t.map(|t| {
                format!(
                    "{:?}{:?}{:?}{:?}{:?}",
                    t.lane.inserts,
                    t.lane.insert_params,
                    t.lane.insert_off,
                    t.lane.insert_disabled,
                    t.lane.hosted
                )
            });
            (v, fx)
        };
        self.tracks
            .iter()
            .filter(|t| t.lane.frozen.is_some())
            .find(|t| {
                now.tracks
                    .iter()
                    .any(|n| n.id == t.id && n.lane.frozen.is_some())
                    && key(self, t.id) != key(now, t.id)
            })
            .map(|t| t.header.name.clone())
    }

    /// Comparable signature (selection flags are not part of undo).
    pub(super) fn sig(&self) -> (Vec<TrackSig>, Vec<ClipSig>, String) {
        (
            self.tracks
                .iter()
                .map(|t| {
                    (
                        t.id,
                        t.header.name.clone(),
                        t.header.mute,
                        t.header.solo,
                        t.header.armed,
                        t.header.volume.to_bits(),
                        t.header.pan.to_bits(),
                        (t.header.colour.r, t.header.colour.g, t.header.colour.b),
                        t.parent,
                        t.height.to_bits(),
                        format!("{:?}{:?}{}", t.lane, t.header.icon, t.studio_hidden),
                    )
                })
                .collect(),
            {
                let mut v: Vec<&crate::arrangement::ArrClip> =
                    self.clips.iter().chain(self.parked.iter()).collect();
                v.sort_by_key(|c| c.id);
                v
            }
            .into_iter()
            .map(|c| {
                (
                    c.id,
                    c.row,
                    c.start,
                    c.length,
                    c.name.clone(),
                    c.notes
                        .iter()
                        .map(|n| {
                            n.start * 3.0
                                + n.length
                                + f64::from(n.pitch) * 1.0e3
                                + f64::from(n.velocity) * 1.0e5
                        })
                        .sum::<f64>()
                        .to_bits(),
                    c.notes.len(),
                    c.audio_edit.clone(),
                    c.controls
                        .iter()
                        .map(|e| (e.id, e.kind, e.number, e.beat.to_bits(), e.value))
                        .collect(),
                )
            })
            .collect(),
            format!(
                "{:?}{:?}{:?}{:?}",
                self.rack.channels, self.rack.patterns, self.inserts.0, self.inserts.1
            ),
        )
    }
}

impl StudioApp {
    /// Forgets undo / redo (a new project was shown).
    pub fn clear_history(&mut self) {
        self.undo.clear();
        self.redo.clear();
        self.refresh_views();
        self.committed = 0;
        self.drag_mark = None;
        if let Some(m) = self.manager.as_mut() {
            m.clear_history();
        }
        self.legacy_saved = Some(self.mix().sig());
        self.gesture = None;
        self.studio.header.auto_write = false; // not saved with a project; a new one starts with it off
        self.auto_takes.clear();
        self.refresh_history_flags();
    }

    pub(super) fn mix_for_plugins(&self) -> Mix {
        self.mix()
    }

    pub(super) fn finish_plugin_gesture(&mut self) {
        self.commit_gesture();
        self.refresh_history_flags();
        self.gesture = None;
    }

    /// Closes a header BPM / SIGNATURE drag as one undo step. Unlike a Fader or an FX knob, neither field is part of
    /// `Mix` (tracks/clips/rack/inserts/...), so `commit_gesture`'s before/after Mix comparison never sees the change
    /// `typed_in_gesture` already applied through the whole drag, and never cuts the step on its own; this does it by
    /// hand, taking the snapshot `typed_in_gesture` opened before its first call and recording it directly.
    pub(super) fn close_header_gesture(&mut self) {
        if let Some(m) = self.manager.as_mut() {
            m.end_step();
        }
        self.gesture = None;
        self.mark_dirty();
        self.refresh_history_flags();
    }

    pub(super) fn mix(&self) -> Mix {
        Self::mix_of(&self.studio)
    }

    fn mix_of(studio: &crate::studio::StudioState) -> Mix {
        Mix {
            tracks: studio.tracks.clone(),
            clips: studio.clips.clone(),
            rack: studio.rack.clone(),
            inserts: (
                studio.inserts.records.clone(),
                studio.inserts.clip_insert.clone(),
            ),
            parked: studio.parked_clips.clone(),
        }
    }

    pub(super) fn restore(&mut self, m: &Mix) {
        let before = self.studio.studio_track_ids();
        self.studio.tracks = m.tracks.clone();
        self.studio.parked_clips = m.parked.clone();
        self.studio.clips = m.clips.clone();
        self.studio.rack = m.rack.clone();
        self.studio.inserts.records = m.inserts.0.clone();
        self.studio.inserts.clip_insert = m.inserts.1.clone();
        self.studio.note_track_change(&before);
        if self.studio.browser.open == Some(0) {
            self.refresh_browser();
        }
    }

    /// Makes one undo entry per gesture (press + drag) that changed the mixer state.
    pub(super) fn commit_gesture(&mut self) {
        if self.gesture.is_none() {
            return; // nothing to compare with: do not copy the arrangement
        }
        let now = self.mix();
        if let Some(name) = self.gesture.as_ref().and_then(|(b, _)| b.frozen_edit(&now)) {
            // a frozen track keeps its clips and inserts: the edit is undone and says why
            if let Some((before, _)) = self.gesture.clone() {
                self.restore(&before);
            }
            self.studio.status_message = frozen_message(&name);
            return;
        }
        let mut recorded = false;
        if let Some((before, pushed)) = self.gesture.as_mut() {
            if !*pushed && before.sig() != now.sig() {
                if self.manager.is_some() && self.bridge.is_some() {
                    // the project is the history's owner: the step is cut now, so two gestures between two frames stay two steps
                    self.committed += 1;
                    recorded = true;
                } else {
                    self.undo.push(before.clone());
                    Self::bound(&mut self.undo, self.undo_budget);
                    self.redo.clear();
                }
                *pushed = true;
                self.mark_dirty();
            }
        }
        if recorded {
            self.sync_to_model();
        }
    }

    /// The stand-alone demo's undo list is bounded by MEMORY (Campaign 9; it was 60 steps): the oldest snapshots are dropped
    /// while the estimated total is over the budget. The newest snapshot always stays.
    pub(super) fn bound(v: &mut Vec<Mix>, budget: usize) {
        let mut total: usize = v.iter().map(Mix::approx_bytes).sum();
        while v.len() > 1 && total > budget {
            total -= v.remove(0).approx_bytes();
        }
    }

    /// Sets the demo history budget (tests; the default comes from the machine's available memory).
    pub fn set_undo_budget(&mut self, bytes: usize) {
        self.undo_budget = bytes;
    }

    pub(super) fn push_undo(&mut self, m: Mix) {
        self.undo.push(m);
        Self::bound(&mut self.undo, self.undo_budget);
    }

    /// True while a project is open: its [`ProjectManager`] owns the state and the history, and the Studio is a view of it.
    pub(super) fn is_backed(&self) -> bool {
        self.manager.is_some() && self.bridge.is_some() && self.studio.project_backed
    }

    pub(super) fn can_undo(&self) -> bool {
        match (&self.manager, self.is_backed()) {
            (Some(m), true) => m.can_undo(),
            _ => !self.undo.is_empty(),
        }
    }

    pub(super) fn can_redo(&self) -> bool {
        match (&self.manager, self.is_backed()) {
            (Some(m), true) => m.can_redo(),
            _ => !self.redo.is_empty(),
        }
    }

    pub(super) fn history_depth(&self) -> usize {
        match (&self.manager, self.is_backed()) {
            (Some(m), true) => m.depth(),
            _ => self.undo.len(),
        }
    }

    pub(super) fn refresh_history_flags(&mut self) {
        self.studio.header.can_undo = self.can_undo();
        self.studio.header.can_redo = self.can_redo();
    }

    /// Writes a finished drag's last movements and release changes while they can still be told apart as its own.
    pub(super) fn finish_drag_writes(&mut self) {
        if self.drag_mark.is_some() {
            self.sync_to_model();
            self.drag_mark = None;
        }
    }

    /// Writes what the Studio shows into the project (the ProjectManager's), once per frame and before an undo. A gesture that
    /// closed since the last call becomes ONE undo step: from the project as it was when the gesture began to the project now.
    /// True when the project changed.
    pub fn sync_to_model(&mut self) -> bool {
        if !self.is_backed() {
            return false;
        }
        if self.bridge.is_none() {
            return false;
        }
        let Some(m) = self.manager.as_mut() else {
            return false;
        };
        let steps = std::mem::take(&mut self.committed);
        let gesture_open = self.gesture.as_ref().is_some_and(|(_, pushed)| !pushed);
        if gesture_open || steps > 0 {
            m.begin_step();
        }
        // a later frame of the drag whose step was just recorded, with nothing else written since
        let continuing = steps == 0 && !gesture_open && self.drag_mark == Some(m.revision());
        let reconciled = self.reconcile_automation();
        if reconciled {
            // the manager's project moved under typed commands the view already shows: the next proposal starts from it
            self.refresh_views();
        }
        let (Some(m), Some(b)) = (self.manager.as_mut(), self.bridge.as_ref()) else {
            return false;
        };
        // ADR-0012: the view writes what it shows into `work`, which begins as the project it last showed; the manager derives typed,
        // validated commands from the difference and applies them to its own project. The view never writes the manager's project,
        // and a view that is a step behind cannot write its old values back. Neither `work` nor `shown` is a copy of the data
        // (ADR-0029): both share the manager's memory, and only what the view changed is ever duplicated, until it is applied.
        let epoch = m.epoch();
        let shown = self.shown.take().filter(|s| s.epoch == epoch);
        let mut shown = shown.unwrap_or_else(|| Shown::now(m));
        let mut work = shown.project.clone();
        let wrote = (b.sync)(&mut self.studio, &mut work);
        let mut changed = reconciled;
        let mut edited = false;
        let mut refused = None;
        if wrote {
            let applied = derive::derive(&shown.project, &work).and_then(|cmds| {
                debug_assert!(shown.gives(&cmds, &work), "the commands are not the change");
                if cmds.is_empty() {
                    Ok(cmds)
                } else if continuing && !reconciled {
                    m.apply_continuation(cmds, &work)
                } else {
                    m.apply_derived(cmds, &work)
                }
            });
            match applied {
                Ok(done) => {
                    // the view changed the project: it is unsaved now, whatever control made the change
                    edited |= !done.is_empty();
                    changed |= !done.is_empty();
                    shown.project = work;
                }
                Err(e) => refused = Some(e),
            }
        }
        if refused.is_none() {
            self.shown = Some(shown.shared_with(m));
        }
        if edited {
            self.mark_dirty();
        }
        let gesture_open = self.gesture.as_ref().is_some_and(|(_, pushed)| !pushed);
        if let Some(m) = self.manager.as_mut() {
            if refused.is_some() {
                // nothing was applied: the step (if any) closes with whatever the project is
                let _ = m.take_pending();
            }
            if steps > 0 {
                // a drag still held: its next frames belong to the step recorded here
                let held = m.end_step() && self.drag.is_some();
                self.drag_mark = held.then(|| m.revision());
            } else {
                if continuing && edited {
                    self.drag_mark = Some(m.revision());
                }
                if !gesture_open {
                    m.drop_step();
                }
            }
        }
        if steps > 0 {
            // a step was cut just now: the history decides whether the shown state is the saved one
            self.mark_dirty();
        }
        if let Some(e) = refused {
            self.show_model();
            self.studio.status_message = format!("That change was refused: {e}");
            changed = true;
        }
        self.refresh_history_flags();
        self.refresh_song();
        changed
    }

    /// Reads what the view only shows (tempo track, automation clips, takes, MIDI knobs) again when the project changed.
    pub(super) fn refresh_song(&mut self) {
        let Some(m) = self.manager.as_ref() else {
            return;
        };
        let now = (m.epoch(), m.revision());
        if self.song_rev == Some(now) {
            return;
        }
        self.song_rev = Some(now);
        self.studio.song = crate::song::SongView::of(m.project());
        if self.studio.browser.open == Some(0) {
            self.refresh_browser(); // the Unassigned Content Area
        }
        self.studio.refresh_position();
        if !matches!(self.drag, Some(Drag::Strip(_))) {
            self.refresh_strip();
        }
    }

    /// The view shows the manager's project as it is now.
    fn refresh_views(&mut self) {
        self.shown = self.manager.as_ref().map(Shown::now);
    }

    /// Test support: whether what the view keeps of the project is the manager's own memory.
    #[doc(hidden)]
    pub fn view_shares_the_project(&self) -> bool {
        match (&self.shown, &self.manager) {
            (Some(s), Some(m)) => s.project.shares_with(m.project()),
            _ => self.shown.is_none(),
        }
    }

    /// Shows the project as the ProjectManager holds it (after an undo, a redo or a change the host made to the project),
    /// keeping the view state (zoom, scroll, selection of what still exists, side panels, the mode shown).
    pub fn show_model(&mut self) {
        let (Some(m), Some(b)) = (self.manager.as_ref(), self.bridge.as_ref()) else {
            return;
        };
        let mut st = (b.from_project)(m.project());
        // what is selected stays selected when it still exists (selection is view state, not part of the project)
        let sel_clips: std::collections::HashSet<i64> = self
            .studio
            .clips
            .iter()
            .chain(self.studio.parked_clips.iter())
            .filter(|c| c.selected)
            .map(|c| c.id)
            .collect();
        for c in st.clips.iter_mut().chain(st.parked_clips.iter_mut()) {
            c.selected = sel_clips.contains(&c.id);
        }
        let sel_tracks: std::collections::HashSet<i64> = self
            .studio
            .tracks
            .iter()
            .filter(|t| t.header.selected)
            .map(|t| t.id)
            .collect();
        for t in &mut st.tracks {
            t.header.selected = sel_tracks.contains(&t.id);
        }
        // the rack's selection is view state too
        let (sc, sp, ss) = (
            self.studio.rack.selected_channel,
            self.studio.rack.selected_pattern,
            self.studio.rack.selected_step,
        );
        let mix = Self::mix_of(&st);
        self.restore(&mix);
        // the transport settings the project owns (tempo, Metronome, count-in, MIDI recording mode) are shown as the project
        // holds them: after an undo / redo or a typed command the view must not keep (and the mirror write back) the old value
        if self.bpm_edit.is_none() {
            self.studio.header.bpm = st.header.bpm.clone();
        }
        if self.sig_edit.is_none() {
            self.studio.header.signature = st.header.signature.clone();
            // the ruler, playhead position and bar / beat calculations read `view.sig_num` (JUCE's project time
            // signature is one value used everywhere): keep it in step with the project so a typed signature change
            // takes effect immediately, not only after the project is reloaded from disk
            self.studio.view.sig_num = st.view.sig_num;
        }
        self.studio.markers = st.markers;
        self.studio.lane_silence = st.lane_silence;
        self.studio.header.metronome_on = st.header.metronome_on;
        self.studio.header.count_in_bars = st.header.count_in_bars;
        self.studio.header.midi_replace = st.header.midi_replace;
        if self.studio.rack.channels.iter().any(|c| c.id == sc) {
            self.studio.rack.selected_channel = sc;
            self.studio.rack.selected_step = ss;
        }
        if self.studio.rack.patterns.iter().any(|p| p.id == sp) {
            self.studio.rack.selected_pattern = sp;
        }
        // what is derived from the project (not part of a snapshot): which strip is whose, who feeds an Insert
        let ins = &st.inserts;
        self.studio.inserts.mapped = ins.mapped.clone();
        self.studio.inserts.feeders = ins.feeders.clone();
        self.studio.inserts.hosted = ins.hosted.clone();
        self.studio.inserts.virtual_base = ins.virtual_base;
        self.studio.inserts.used = ins.used;
        self.studio.inserts.track_out_insert = ins.track_out_insert.clone();
        self.studio.unassigned_meta = st.unassigned_meta.clone();
        // the view now shows the project as the manager holds it: later proposals are differences from this
        self.refresh_views();
        self.refresh_song();
        self.refresh_history_flags();
    }

    /// Runs a typed project command through the ProjectManager (ADR-0007): atomic, ONE undo step, and the Studio then shows the
    /// project as the command left it. `Err` carries the reason (the project is untouched); with no project open it is refused.
    pub fn apply_command(
        &mut self,
        c: yamaar_edit::manager::ProjectCommand,
    ) -> Result<(), yamaar_edit::manager::CommandError> {
        if !self.is_backed() {
            return Err(yamaar_edit::manager::CommandError::Refused(
                "no project is open".into(),
            ));
        }
        self.sync_to_model();
        let Some(m) = self.manager.as_mut() else {
            return Err(yamaar_edit::manager::CommandError::Refused(
                "no project is open".into(),
            ));
        };
        m.apply(c)?;
        self.show_model();
        // a typed command made inside a wrapped view edit (`edit`) has recorded its OWN step: the wrapper's gesture starts again from
        // what is shown now, so the same change is not recorded a second time as a step of the wrapper
        if self.gesture.is_some() {
            self.gesture = Some((self.mix(), false));
            if let Some(m) = self.manager.as_mut() {
                m.drop_step();
            }
        }
        self.mark_dirty();
        Ok(())
    }

    /// Applies a typed command made while a gesture (or one wrapped undo step) is open, with NO step of its own: the step is cut
    /// when the gesture commits (`sync_to_model`). The project is brought up to date first, so the step's start is exact.
    pub(super) fn typed_in_gesture(
        &mut self,
        c: yamaar_edit::manager::ProjectCommand,
    ) -> Result<(), yamaar_edit::manager::CommandError> {
        use yamaar_edit::manager::CommandError;
        if !self.is_backed() {
            return Err(CommandError::Refused("no project is open".into()));
        }
        self.sync_to_model();
        let Some(m) = self.manager.as_mut() else {
            return Err(CommandError::Refused("no project is open".into()));
        };
        m.begin_step();
        m.apply_in_gesture(c)
    }

    /// As [`Self::typed_in_gesture`], for a command that may write a clip on a later movement of a drag. Once that drag's
    /// step is recorded the change belongs to it: a second step opened here would be dropped, and dropping a change of
    /// clips turns the whole history into whole-project deltas.
    pub(super) fn typed_in_drag(
        &mut self,
        c: yamaar_edit::manager::ProjectCommand,
    ) -> Result<(), yamaar_edit::manager::CommandError> {
        self.sync_to_model();
        let recorded = self.drag.is_some() && self.gesture.as_ref().is_some_and(|(_, p)| *p);
        match (self.manager.as_mut(), self.shown.as_ref()) {
            (Some(m), Some(view)) if recorded && self.drag_mark == Some(m.revision()) => {
                m.apply_continuation(vec![c], &view.project)?;
                self.drag_mark = Some(m.revision());
                self.mark_dirty();
                Ok(())
            }
            _ => self.typed_in_gesture(c),
        }
    }

    /// Makes the project, as the host changed it through `f`, ONE undo step, and shows it.
    pub fn edit_project<R>(
        &mut self,
        f: impl FnOnce(&mut yamaar_model::Project) -> R,
    ) -> Option<R> {
        self.sync_to_model();
        let m = self.manager.as_mut()?;
        // ADR-0012: typed, validated commands derived from what `f` did to a copy; refused as a whole when they would damage the project
        match m.edit_checked(f) {
            Ok((r, changed)) => {
                if changed {
                    self.show_model();
                    self.mark_dirty();
                }
                Some(r)
            }
            Err(e) => {
                self.studio.status_message = format!("The change was refused: {e}");
                None
            }
        }
    }

    /// Makes the state as it is now one undo step (for a change the host makes to the project itself, like a finished
    /// recording; call it BEFORE the Studio is rebuilt from the changed project).
    pub fn remember_for_undo(&mut self) {
        if self.is_backed() {
            self.sync_to_model();
            if let Some(m) = self.manager.as_mut() {
                m.drop_step();
                m.begin_step();
            }
            self.committed += 1;
            self.mark_dirty();
            self.refresh_history_flags();
            return;
        }
        let now = self.mix();
        self.push_undo(now);
        self.redo.clear();
        self.mark_dirty();
        self.refresh_history_flags();
    }

    pub fn undo(&mut self) -> bool {
        if self.edit_blocked() {
            return false;
        }
        if self.is_backed() {
            self.sync_to_model();
            if !self.manager.as_mut().is_some_and(|m| m.undo()) {
                return false;
            }
            self.show_model();
            self.mark_dirty();
            return true;
        }
        let Some(prev) = self.undo.pop() else {
            return false;
        };
        let m = self.mix();
        self.redo.push(m);
        Self::bound(&mut self.redo, self.undo_budget);
        self.restore(&prev);
        self.mark_dirty();
        self.refresh_history_flags();
        true
    }

    pub fn redo(&mut self) -> bool {
        if self.edit_blocked() {
            return false;
        }
        if self.is_backed() {
            self.sync_to_model();
            if !self.manager.as_mut().is_some_and(|m| m.redo()) {
                return false;
            }
            self.show_model();
            self.mark_dirty();
            return true;
        }
        let Some(next) = self.redo.pop() else {
            return false;
        };
        let m = self.mix();
        self.push_undo(m);
        self.restore(&next);
        self.mark_dirty();
        self.refresh_history_flags();
        true
    }

    /// The host calls this after it wrote the project: the state now shown is the saved one.
    pub fn mark_saved(&mut self) {
        self.save_requested = false;
        if let Some(m) = self.manager.as_mut() {
            m.mark_saved();
        }
        self.legacy_saved = Some(self.mix().sig());
        self.studio.header.unsaved = false;
    }

    /// The project is not the saved state of any file (a recovered copy): it stays unsaved until it is saved.
    pub fn mark_unsaved_project(&mut self) {
        if let Some(m) = self.manager.as_mut() {
            m.mark_unsaved();
        }
        self.mark_dirty();
    }

    /// Sets the unsaved state from the truth: with a project open, the project's history says whether the shown state is the
    /// saved one (undoing back to it is saved again, redo or a new edit away from it is unsaved); without one, the demo's
    /// state is compared with the state last saved (or the start). The one place that sets the unsaved state.
    pub fn mark_dirty(&mut self) {
        self.studio.header.unsaved = if self.is_backed() {
            self.manager.as_ref().is_some_and(|m| m.is_modified())
        } else {
            let now = self.mix().sig();
            self.legacy_saved.as_ref().is_none_or(|saved| *saved != now)
        };
    }
}
