//! An undo step's picture of a project that is sparse in its clips: everything else is kept whole, as it was, and of the
//! clips (the bulk of a large project) only those a gesture touches. Two of them (before and after) restore exactly what a
//! whole-project delta would, without ever copying the clip list.
//!
//! [`Parts::capture`] is called BEFORE each command and remembers a clip at its first touch only, so a drag that sends one
//! command per mouse move keeps one old value. [`Touch::add`] says which clips a command writes; the few cases it cannot say make
//! the manager keep a whole copy of the project instead. Debug builds check every step against a whole copy.

use super::ProjectCommand as C;
use std::collections::{HashMap, HashSet};
use yamaar_model::{takes, Clip, Project};

#[derive(Debug, Clone)]
struct Clips {
    /// The clip ids in order, when clips were added, removed or reordered (else the list kept its shape).
    order: Option<(Vec<i64>, HashSet<i64>)>,
    /// Clip values by id: every clip that was changed or removed.
    values: HashMap<i64, Clip>,
}

#[derive(Debug, Clone)]
pub(super) struct Parts {
    /// The project with an empty clip list.
    rest: Project,
    clips: Option<Clips>,
}

/// Which clips a command can write.
#[derive(Default)]
pub(super) struct Touch {
    /// Clips are added, removed or reordered.
    order: bool,
    /// Existing clips that are changed or removed.
    clips: HashSet<i64>,
}

impl Touch {
    /// Whether clips are added, removed, reordered or changed.
    pub(super) fn clips(&self) -> bool {
        self.order || !self.clips.is_empty()
    }

    fn all(&mut self, clips: impl IntoIterator<Item = i64>) {
        self.clips.extend(clips);
    }

    /// What `c` writes when it is run on `p`. False: only a copy of the whole project can hold that.
    pub(super) fn add(&mut self, p: &Project, c: &C) -> bool {
        match c {
            C::Batch(list) => match list.as_slice() {
                [one] => return self.add(p, one),
                // Which clips a command writes is read from the project BEFORE the batch. That is right when it depends on the
                // clips alone (their track, their Insert, their take group): a clip an earlier command changed is held already.
                _ => return list.iter().all(|c| self.add(p, c)),
            },
            // lane headers are held with the rest of the project; no clip is written
            C::ClearLaneMuteSolo => {}
            C::Edit => return false,
            C::AddClips { .. }
            | C::SetClipOrder { .. }
            | C::LinkedCopy { .. }
            | C::AddAutomationClip { .. } => self.order = true,
            C::RemoveClips { clips } => {
                self.order = true;
                self.all(clips.iter().copied());
            }
            C::DeleteClip { clip } => {
                self.order = true;
                self.clips.insert(clip.get());
            }
            C::DeleteTrack { track } | C::DeleteTrackAndClips { track } => {
                // (a frozen track gives its own clips back)
                self.order = true;
                let on = p.clips.iter().filter(|c| c.track_id == track.get());
                self.all(on.map(|c| c.id));
            }
            C::ChooseTake { group, .. }
            | C::DeleteTake { group, .. }
            | C::FlattenTakes { group } => {
                self.order = true;
                let of = p.clips.iter().filter(|c| takes::group_of(c) == Some(*group));
                self.all(of.map(|c| c.id));
            }
            C::DeleteInsert { insert } => {
                let routed = p.clips.iter().filter(|c| c.insert_index == insert.get());
                self.all(routed.map(|c| c.id));
            }
            C::SetClips { clips } => self.all(clips.iter().map(|c| c.id)),
            C::AssignClips { clips, .. } | C::AssignClipsToNewTrack { clips, .. } => {
                self.all(clips.iter().copied());
            }
            C::SetClipMidi { clip, .. } => {
                self.clips.insert(*clip);
            }
            // the routed clip only; the strip number a track gives up or takes is not clip data
            C::AssignClipInsert { clip, .. }
            | C::ClearClipInsert { clip }
            | C::MakeUnique { clip }
            | C::SetAutomationClip { clip, .. }
            | C::RetargetAutomationClip { clip, .. } => {
                self.clips.insert(clip.get());
            }
            // these write no clip (a new command must be put on one side or the other: there is no `_` here)
            C::Track(_)
            | C::SetInsertSettings { .. }
            | C::AddSend { .. }
            | C::RemoveSend { .. }
            | C::SetTrackOutput { .. }
            | C::AddHostedEffect { .. }
            | C::AddEffect { .. }
            | C::RemoveEffect { .. }
            | C::MoveEffect { .. }
            | C::SetEffect { .. }
            | C::SetSidechain { .. }
            | C::AddTrack { .. }
            | C::SetTracks { .. }
            | C::RemoveTracks { .. }
            | C::SetTrackOrder { .. }
            | C::SetTrackParent { .. }
            | C::SetGraphLayout { .. }
            | C::RenameTrack { .. }
            | C::SetTrackColour { .. }
            | C::SetTrackMidiRouting { .. }
            | C::SetTrackAudioInput { .. }
            | C::SetAutomation { .. }
            | C::AddAutomationPoint { .. }
            | C::MoveAutomationPoint { .. }
            | C::DeleteAutomationPoint { .. }
            | C::SetAutomationPointCurve { .. }
            | C::SetControl { .. }
            | C::SetMidiKnob { .. }
            | C::SetAssets { .. }
            | C::SetSettings { .. }
            | C::SetTempo { .. }
            | C::SetTempoChange { .. }
            | C::MoveTempoChange { .. }
            | C::DeleteTempoChange { .. }
            | C::SetTimeSignature { .. }
            | C::SetMetronome { .. }
            | C::SetCountIn { .. }
            | C::SetMidiReplace { .. }
            | C::AddMarker { .. }
            | C::RenameMarker { .. }
            | C::MoveMarker { .. }
            | C::DeleteMarker { .. }
            | C::RenameTake { .. }
            | C::SetBeatLabData { .. }
            | C::SetRawKeys { .. }
            // (patterns, channels, steps and notes live in the rack section; pattern clips are not written)
            | C::SetRack { .. }
            | C::AddPattern
            | C::DeletePattern { .. }
            | C::RenamePattern { .. }
            | C::SetPatternSteps { .. }
            | C::SetPatternSwing { .. }
            | C::SetStep { .. }
            | C::SetNotes { .. }
            | C::AddChannel { .. }
            | C::AddSampleChannel { .. }
            | C::AddPluginChannel { .. }
            | C::DeleteChannel { .. }
            | C::SetChannel { .. }
            | C::SetSampleParams { .. }
            | C::SetChannelOutput { .. }
            | C::SetCreationMode { .. }
            | C::SetProjectInfo { .. } => {}
        }
        true
    }
}

fn unique_ids(clips: &[Clip]) -> Option<(Vec<i64>, HashSet<i64>)> {
    let order: Vec<i64> = clips.iter().map(|c| c.id).collect();
    let set: HashSet<i64> = order.iter().copied().collect();
    (set.len() == order.len()).then_some((order, set))
}

impl Parts {
    /// No clip captured yet: everything else of `p` as it is.
    pub(super) fn new(p: &Project) -> Parts {
        Parts {
            rest: p.clone_without_clips(),
            clips: None,
        }
    }

    /// Remembers the clips `c` is about to change in `p` (those already held are left as they are). False when `c` cannot
    /// be held this way: an unknown command, or clips that do not have distinct ids.
    pub(super) fn capture(&mut self, p: &Project, c: &C) -> bool {
        let mut t = Touch::default();
        if !t.add(p, c) {
            return false;
        }
        if t.order || !t.clips.is_empty() {
            if self.clips.is_none() {
                // ids must name one clip each for the values to be put back exactly
                if unique_ids(&p.clips).is_none() {
                    return false;
                }
                self.clips = Some(Clips {
                    order: None,
                    values: HashMap::new(),
                });
            }
            let Some(held) = self.clips.as_mut() else {
                return false;
            };
            if t.order && held.order.is_none() {
                // no clip was added or removed until now, so the list still has its first shape
                held.order = unique_ids(&p.clips);
                if held.order.is_none() {
                    return false;
                }
            }
            if !t.clips.is_empty() {
                for clip in p.clips.iter().filter(|x| t.clips.contains(&x.id)) {
                    // a clip this step added has no earlier value
                    let added = held
                        .order
                        .as_ref()
                        .is_some_and(|(_, set)| !set.contains(&clip.id));
                    if !added && !held.values.contains_key(&clip.id) {
                        held.values.insert(clip.id, clip.clone());
                    }
                }
            }
        }
        true
    }

    /// Whether applying `self` already takes back anything `c` does: `c` adds, removes and reorders no clip, and every
    /// clip it writes is held here or was added by this step.
    pub(super) fn owns(&self, p: &Project, c: &C) -> bool {
        let mut t = Touch::default();
        if !t.add(p, c) || t.order {
            return false;
        }
        t.clips.iter().all(|id| {
            self.clips.as_ref().is_some_and(|held| {
                held.values.contains_key(id)
                    || held
                        .order
                        .as_ref()
                        .is_some_and(|(_, set)| !set.contains(id))
            })
        })
    }

    /// Drops every clip value that is the same in `now`.
    pub(super) fn prune(&mut self, now: &Project) {
        if let Some(held) = &mut self.clips {
            let same_shape = held.order.as_ref().is_some_and(|(o, _)| {
                o.len() == now.clips.len() && o.iter().zip(&now.clips).all(|(a, b)| *a == b.id)
            });
            if same_shape {
                held.order = None;
            }
            for c in &now.clips {
                if held.values.get(&c.id).is_some_and(|v| v == c) {
                    held.values.remove(&c.id);
                }
            }
            if held.order.is_none() && held.values.is_empty() {
                self.clips = None;
            }
        }
    }

    /// Whether anything saved differs from `now` (after [`Parts::prune`]).
    pub(super) fn differs(&self, now: &Project) -> bool {
        // every field but the clips and the runtime-only ones, which equality ignores
        let Project {
            version,
            id,
            name,
            notes,
            modified,
            settings,
            assets,
            tracks,
            clips: _,
            beat_lab_lanes,
            inserts,
            insert_channels,
            lanes_bypassed: _,
            beat_lab_resolved: _,
            has_arrangement,
            warnings,
            raw,
        } = &self.rest;
        self.clips.is_some()
            || *version != now.version
            || *id != now.id
            || *name != now.name
            || *notes != now.notes
            || *modified != now.modified
            || *settings != now.settings
            || *assets != now.assets
            || *tracks != now.tracks
            || *beat_lab_lanes != now.beat_lab_lanes
            || *inserts != now.inserts
            || *insert_channels != now.insert_channels
            || *has_arrangement != now.has_arrangement
            || *warnings != now.warnings
            || *raw != now.raw
    }

    /// Whether any clip is held.
    pub(super) fn holds_clips(&self) -> bool {
        self.clips.is_some()
    }

    /// The same things as they are in `now`: what applying `self` to `now` overwrites.
    pub(super) fn mirror(&self, now: &Project) -> Parts {
        let clips = self.clips.as_ref().map(|held| {
            let mut values = HashMap::new();
            for c in &now.clips {
                let added = held
                    .order
                    .as_ref()
                    .is_some_and(|(_, set)| !set.contains(&c.id));
                if added || held.values.contains_key(&c.id) {
                    values.insert(c.id, c.clone());
                }
            }
            Clips {
                order: held.order.as_ref().map(|_| {
                    let order: Vec<i64> = now.clips.iter().map(|c| c.id).collect();
                    let set = order.iter().copied().collect();
                    (order, set)
                }),
                values,
            }
        });
        Parts {
            rest: now.clone_without_clips(),
            clips,
        }
    }

    /// Puts what is held into `p`.
    pub(super) fn apply(&self, p: &mut Project) {
        let clips = std::mem::take(&mut p.clips);
        *p = self.rest.clone();
        p.clips = clips;
        if let Some(held) = &self.clips {
            match &held.order {
                Some((order, _)) => {
                    let mut rest: HashMap<i64, Clip> = std::mem::take(&mut p.clips)
                        .into_iter()
                        .map(|c| (c.id, c))
                        .collect();
                    p.clips.reserve(order.len());
                    p.clips.extend(order.iter().filter_map(|id| {
                        let kept = rest.remove(id);
                        held.values.get(id).cloned().or(kept)
                    }));
                }
                None => {
                    for c in &mut p.clips {
                        if let Some(v) = held.values.get(&c.id) {
                            c.clone_from(v);
                        }
                    }
                }
            }
        }
    }

    pub(super) fn approx_bytes(&self) -> usize {
        use yamaar_model::project::approx_clip_bytes;
        self.rest.approx_bytes()
            + self.clips.as_ref().map_or(0, |c| {
                c.values.values().map(approx_clip_bytes).sum::<usize>()
                    + c.order.as_ref().map_or(0, |(o, _)| o.len() * 24)
            })
    }
}
