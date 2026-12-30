//! Gesture boundary (ADR-0012): the Studio view PROPOSES a project (`proposal`, what its own state writes into a
//! copy of the project it last showed, `base`); the manager derives from the difference a list of typed, validated commands and
//! applies them to ITS project. The view never writes the manager's project.
//!
//! * Only the view's own changes (`base` -> `proposal`) are applied, to the manager's CURRENT project: a view that is a step
//!   behind (a typed command, a recording, an undo changed the project since it was shown) cannot write its old values back.
//! * Every command is validated like a command made by any other caller; the whole list is all-or-nothing, and the result may
//!   not add a KIND of problem the project did not have (a message the validator did not already give; a project that already
//!   has a clip with an unlisted asset may get another clip of it) (`yamaar_model::validate`): a clip pointing at an asset that is not listed, a
//!   second Master, a duplicate id, a tempo outside 20..=300.
//! * The derivation is TOTAL: it accounts for every field of [`Project`]; when the commands applied to `base` would not give
//!   `proposal` the proposal is refused, never partly applied (`Refused("internal: ...")`).

use super::{CommandError, ProjectCommand, ProjectManager};
use yamaar_model::{Clip, ClipKind, Project, Track, TrackKind};

/// True when `a` and `b` differ in nothing but their notes, controller events and program changes.
fn same_but_midi(a: &Clip, b: &Clip) -> bool {
    a.id == b.id
        && a.track_id == b.track_id
        && a.kind == b.kind
        && a.name == b.name
        && a.start == b.start
        && a.length == b.length
        && a.reversed == b.reversed
        && a.stretched == b.stretched
        && a.source_length == b.source_length
        && a.asset_id == b.asset_id
        && a.source_offset_seconds == b.source_offset_seconds
        && a.beat_lab_lane == b.beat_lab_lane
        && a.insert_index == b.insert_index
        && a.raw == b.raw
}

/// The typed commands that turn `base` into `now` (empty when they are equal). `Err` when no list of commands does.
pub fn derive(base: &Project, now: &Project) -> Result<Vec<ProjectCommand>, CommandError> {
    let mut out: Vec<ProjectCommand> = Vec::new();
    if base == now {
        return Ok(out);
    }
    // ---- tracks: added (parents first), changed, removed after their clips moved, then the order
    let mut added: Vec<(usize, &Track)> = now
        .tracks
        .iter()
        .enumerate()
        .filter(|(_, t)| base.track(t.id).is_none())
        .collect();
    let mut known: Vec<i64> = base.tracks.iter().map(|t| t.id).collect();
    let mut ordered = Vec::new();
    while !added.is_empty() {
        let before = added.len();
        let mut rest = Vec::new();
        for (i, t) in added {
            if t.parent_id == -1 || known.contains(&t.parent_id) {
                known.push(t.id);
                ordered.push((i, t));
            } else {
                rest.push((i, t));
            }
        }
        added = rest;
        if added.len() == before {
            // a parent that is neither old nor new: add them anyway, the validator reports it
            ordered.append(&mut added);
        }
    }
    // the tracks that go are removed further down and are still in the list while the new ones are added, so a new track is
    // placed by its neighbour (before the first track that follows it in `now` and is there already), not by its number
    let mut listed: Vec<i64> = base.tracks.iter().map(|t| t.id).collect();
    let mut is_listed: std::collections::HashSet<i64> = listed.iter().copied().collect();
    for (i, t) in ordered {
        let next = now.tracks[i + 1..]
            .iter()
            .find(|n| is_listed.contains(&n.id));
        let index = next
            .and_then(|n| listed.iter().position(|id| *id == n.id))
            .unwrap_or(listed.len());
        listed.insert(index, t.id);
        is_listed.insert(t.id);
        out.push(ProjectCommand::AddTrack {
            index,
            track: Box::new(t.clone()),
        });
    }
    // a track whose only change is a mixer value (Mute, Solo, Arm, fader, pan) is the typed track command; any other change
    // of a track is a `SetTracks` of that track
    let mut changed_tracks: Vec<Track> = Vec::new();
    for t in &now.tracks {
        let Some(o) = base.track(t.id) else { continue };
        if o == t {
            continue;
        }
        let mut probe = o.clone();
        probe.mute = t.mute;
        probe.solo = t.solo;
        probe.armed = t.armed;
        probe.volume = t.volume;
        probe.pan = t.pan;
        if probe == *t && t.kind != TrackKind::Master {
            if o.mute != t.mute {
                out.push(ProjectCommand::Track(crate::Command::SetMute {
                    track: t.id,
                    value: t.mute,
                }));
            }
            if o.solo != t.solo {
                out.push(ProjectCommand::Track(crate::Command::SetSolo {
                    track: t.id,
                    value: t.solo,
                }));
            }
            if o.armed != t.armed {
                out.push(ProjectCommand::Track(crate::Command::SetArm {
                    track: t.id,
                    value: t.armed,
                }));
            }
            if o.volume != t.volume {
                out.push(ProjectCommand::Track(crate::Command::SetVolume {
                    track: t.id,
                    value: t.volume,
                }));
            }
            if o.pan != t.pan {
                out.push(ProjectCommand::Track(crate::Command::SetPan {
                    track: t.id,
                    value: t.pan,
                }));
            }
        } else {
            changed_tracks.push(t.clone());
        }
    }
    if !changed_tracks.is_empty() {
        out.push(ProjectCommand::SetTracks {
            tracks: changed_tracks,
        });
    }
    // ---- clips (ids are looked up in a map: a project may hold thousands)
    use std::collections::{HashMap, HashSet};
    let mut base_by_id: HashMap<i64, &Clip> = HashMap::with_capacity(base.clips.len());
    for c in &base.clips {
        base_by_id.entry(c.id).or_insert(c);
    }
    let now_set: HashSet<i64> = now.clips.iter().map(|c| c.id).collect();
    let new_clips: Vec<Clip> = now
        .clips
        .iter()
        .filter(|c| !base_by_id.contains_key(&c.id))
        .cloned()
        .collect();
    let gone_clips: Vec<i64> = base
        .clips
        .iter()
        .filter(|c| !now_set.contains(&c.id))
        .map(|c| c.id)
        .collect();
    if !new_clips.is_empty() {
        out.push(ProjectCommand::AddClips { clips: new_clips });
    }
    let mut geometry = Vec::new();
    for n in &now.clips {
        let Some(o) = base_by_id.get(&n.id) else {
            continue;
        };
        if *o == n {
            continue;
        }
        if n.kind == ClipKind::Midi && o.kind == ClipKind::Midi && same_but_midi(o, n) {
            out.push(ProjectCommand::SetClipMidi {
                clip: n.id,
                notes: n.notes.clone(),
                controls: n.controls.clone(),
                programs: n.programs.clone(),
            });
        } else {
            geometry.push(n.clone());
        }
    }
    if !geometry.is_empty() {
        out.push(ProjectCommand::SetClips { clips: geometry });
    }
    if !gone_clips.is_empty() {
        out.push(ProjectCommand::RemoveClips { clips: gone_clips });
    }
    let gone_tracks: Vec<i64> = base
        .tracks
        .iter()
        .filter(|t| now.track(t.id).is_none())
        .map(|t| t.id)
        .collect();
    if !gone_tracks.is_empty() {
        out.push(ProjectCommand::RemoveTracks {
            tracks: gone_tracks,
        });
    }
    // order of what is left (tracks, then clips): predicted from the ids alone (no copy of the project); a `SetTrackOrder` /
    // `SetClipOrder` only when the commands above would not already give it
    listed.retain(|id| now.track(*id).is_some());
    let master = now
        .tracks
        .iter()
        .find(|t| t.kind == TrackKind::Master)
        .map(|t| t.id);
    let others = |ids: &[i64]| {
        ids.iter()
            .copied()
            .filter(|id| Some(*id) != master)
            .collect::<Vec<i64>>()
    };
    let now_all: Vec<i64> = now.tracks.iter().map(|t| t.id).collect();
    let now_ids = others(&now_all);
    if others(&listed) != now_ids {
        // as `SetTrackOrder` does it: the Master stays last if it was, and at its number otherwise
        let at = listed.iter().position(|id| Some(*id) == master);
        let last = at.is_some_and(|i| i + 1 == listed.len());
        listed = now_ids.clone();
        if let (Some(at), Some(m)) = (at, master) {
            let at = if last {
                listed.len()
            } else {
                at.min(listed.len())
            };
            listed.insert(at, m);
        }
        out.push(ProjectCommand::SetTrackOrder { order: now_ids });
    }
    // no command moves the Master: a change that would is refused here, in every build
    if listed != now_all {
        return Err(CommandError::Refused(
            "internal: the proposed change could not be expressed as commands".into(),
        ));
    }
    let now_clip_ids: Vec<i64> = now.clips.iter().map(|c| c.id).collect();
    let mut pred_clips: Vec<i64> = base
        .clips
        .iter()
        .map(|c| c.id)
        .filter(|i| now_set.contains(i))
        .collect();
    pred_clips.extend(
        now.clips
            .iter()
            .map(|c| c.id)
            .filter(|i| !base_by_id.contains_key(i)),
    );
    if pred_clips != now_clip_ids {
        out.push(ProjectCommand::SetClipOrder {
            order: now_clip_ids,
        });
    }
    // ---- everything else
    if base.assets != now.assets {
        out.push(ProjectCommand::SetAssets {
            assets: now.assets.clone(),
        });
    }
    if base.settings != now.settings {
        out.push(ProjectCommand::SetSettings {
            settings: Box::new(now.settings.clone()),
        });
    }
    if base.beat_lab_lanes != now.beat_lab_lanes
        || base.inserts != now.inserts
        || base.insert_channels != now.insert_channels
    {
        out.push(ProjectCommand::SetBeatLabData {
            lanes: now.beat_lab_lanes.clone(),
            inserts: now.inserts.clone(),
            insert_channels: now.insert_channels.clone(),
        });
    }
    if base.raw != now.raw {
        if let Some(c) = ProjectManager::classify_rack_between(base, now) {
            out.push(c);
        } else {
            let set: Vec<_> = now
                .raw
                .iter()
                .filter(|(k, v)| base.raw.get(k) != Some(*v))
                .map(|(k, v)| (k.to_string(), v.clone()))
                .collect();
            let remove: Vec<_> = base
                .raw
                .keys()
                .filter(|k| !now.raw.contains(k))
                .map(str::to_string)
                .collect();
            out.push(ProjectCommand::SetRawKeys { set, remove });
        }
    }
    if base.version != now.version
        || base.id != now.id
        || base.name != now.name
        || base.notes != now.notes
        || base.modified != now.modified
        || base.has_arrangement != now.has_arrangement
        || base.warnings != now.warnings
    {
        out.push(ProjectCommand::SetProjectInfo {
            version: now.version,
            id: now.id.clone(),
            name: now.name.clone(),
            notes: now.notes.clone(),
            modified: now.modified.clone(),
            has_arrangement: now.has_arrangement,
            warnings: now.warnings.clone(),
        });
    }
    Ok(out)
}

/// Applies commands to a standalone project: the same arithmetic the manager runs, without its history.
pub fn replay(p: &mut Project, cmds: &[ProjectCommand]) -> Result<(), CommandError> {
    for c in cmds {
        ProjectManager::run_child(p, c)?;
    }
    Ok(())
}

/// [`derive`] plus the proof that the commands applied to `base` give exactly `now` (a copy of the project is made: for the host
/// edits, the tests and debug builds; the per-frame gesture path relies on the derivation being total and is tested against
/// this).
pub fn derive_checked(base: &Project, now: &Project) -> Result<Vec<ProjectCommand>, CommandError> {
    let out = derive(base, now)?;
    let mut check = base.clone();
    for c in &out {
        ProjectManager::run_child(&mut check, c)?;
    }
    if check != *now {
        return Err(CommandError::Refused(
            "internal: the proposed change could not be expressed as commands".into(),
        ));
    }
    Ok(out)
}

impl ProjectManager {
    /// `SetRack` when only the Channel Rack differs between `base` and `now` (keeps the rack's own validation).
    pub(super) fn classify_rack_between(base: &Project, now: &Project) -> Option<ProjectCommand> {
        Self::classify_rack(base, now)
    }

    /// Applies the view's change (`base` -> `proposal`) to the manager's project as typed commands, all or nothing, without
    /// closing an undo step (the caller closes the gesture with [`ProjectManager::record_step`]). Returns the commands applied.
    pub fn propose(
        &mut self,
        base: &Project,
        proposal: &Project,
    ) -> Result<Vec<ProjectCommand>, CommandError> {
        let cmds = if cfg!(debug_assertions) {
            derive_checked(base, proposal)?
        } else {
            derive(base, proposal)?
        };
        self.apply_derived(cmds, proposal)
    }

    /// Applies commands derived from a view's change, all or nothing, WITHOUT copying the project: what each command touches is
    /// remembered first (`log`) and put back when a command or the validator refuses. The result may not add a KIND of problem
    /// the project did not have. Runtime-only fields follow `runtime_from`. Returns the commands applied (empty when the project
    /// already had what they say).
    pub fn apply_derived(
        &mut self,
        cmds: Vec<ProjectCommand>,
        runtime_from: &Project,
    ) -> Result<Vec<ProjectCommand>, CommandError> {
        // (the runtime fields need nothing: every step keeps them)
        if self.open.is_none() && !cmds.is_empty() {
            self.before_foreign_change(&cmds);
        }
        self.run_derived(cmds, runtime_from)
    }

    /// As [`ProjectManager::apply_derived`], for a later frame of a gesture whose undo step is already recorded (a drag sends
    /// one change per mouse move). The caller vouches that nothing else changed the project since that gesture's last
    /// commands. When the newest step can take these changes back (it holds every clip they write, and they neither add,
    /// remove nor reorder clips) they belong to it: the history stays as it is, and `undo` takes the whole gesture back.
    /// Anything else is applied exactly as `apply_derived` applies it.
    pub fn apply_continuation(
        &mut self,
        cmds: Vec<ProjectCommand>,
        runtime_from: &Project,
    ) -> Result<Vec<ProjectCommand>, CommandError> {
        let owned = self.open.is_none()
            && self.redo.is_empty()
            && matches!(
                self.undo.last().map(|s| &s.inverse),
                Some(super::Inverse::Parts(before, _)) if cmds.iter().all(|c| before.owns(&self.project, c))
            );
        if !owned {
            return self.apply_derived(cmds, runtime_from);
        }
        let named = self.pending.len();
        let done = self.run_derived(cmds, runtime_from)?;
        // the step is already recorded and named: nothing waits for the next one
        self.pending.truncate(named);
        // saved while the gesture was going on: that state is no longer what this step leads to
        if !done.is_empty() && self.saved_depth == Some(self.undo.len()) {
            self.saved_depth = None;
        }
        Ok(done)
    }

    fn run_derived(
        &mut self,
        cmds: Vec<ProjectCommand>,
        runtime_from: &Project,
    ) -> Result<Vec<ProjectCommand>, CommandError> {
        if cmds.is_empty() {
            self.adopt_runtime(runtime_from);
            return Ok(cmds);
        }
        let issues_before = Self::problems(&self.project);
        let mut done: Vec<(super::log::Undo, Option<crate::Command>)> = Vec::new();
        let mut changed = false;
        let mut failure: Option<CommandError> = None;
        for c in &cmds {
            let held = match self.open.as_mut().map(|o| &mut o.start) {
                Some(super::Start::Parts(before)) => before.capture(&self.project, c),
                _ => true,
            };
            if !held {
                self.keep_whole();
            }
            let undo = super::log::capture(&self.project, c);
            let mixer_inverse = if let ProjectCommand::Track(t) = c {
                match t.apply(&mut self.project) {
                    Ok(inv) => Some(inv),
                    Err(e) => {
                        failure = Some(e.into());
                        break;
                    }
                }
            } else {
                if let Err(e) = Self::run_child(&mut self.project, c) {
                    failure = Some(e);
                    break;
                }
                None
            };
            done.push((undo, mixer_inverse));
            changed = true;
        }
        if failure.is_none() {
            if let Some(i) = Self::problems(&self.project)
                .into_iter()
                .find(|i| !issues_before.iter().any(|b| b.message == i.message))
            {
                failure = Some(CommandError::Refused(format!("{}: {}", i.path, i.message)));
            }
        }
        if let Some(e) = failure {
            for (undo, inv) in done.into_iter().rev() {
                match inv {
                    Some(inv) => {
                        let _ = inv.apply(&mut self.project);
                    }
                    None => super::log::restore(&mut self.project, undo),
                }
            }
            return Err(e);
        }
        self.adopt_runtime(runtime_from);
        if !changed {
            return Ok(Vec::new());
        }
        self.derived += cmds.len() as u64;
        self.revision += 1;
        self.pending.extend(cmds.iter().cloned());
        self.push_event(super::Change::Committed(self.revision));
        Ok(cmds)
    }

    /// What the validator reports, except an Unassigned clip (`trackId` -1, ADR-0004: content that belongs to no track is legal).
    fn problems(p: &Project) -> Vec<yamaar_model::Issue> {
        yamaar_model::validate(p)
            .into_iter()
            .filter(|i| !(i.path.ends_with(".trackId") && i.message == "track -1 does not exist"))
            .collect()
    }

    /// The runtime-only fields (never saved, not compared) follow the view's.
    fn adopt_runtime(&mut self, from: &Project) {
        self.project.lanes_bypassed = from.lanes_bypassed;
        if self.project.beat_lab_resolved != from.beat_lab_resolved {
            self.project.beat_lab_resolved = from.beat_lab_resolved.clone();
        }
    }
}
