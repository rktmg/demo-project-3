//! The Project State Manager (ADR-0007, Master Architecture phase D): the one owner of a [`Project`] that applies
//! [`ProjectCommand`]s transactionally, owns Undo/Redo, and publishes immutable [`EngineSnapshot`]s.
//!
//! * **Transactional**: a command either commits whole or leaves the project exactly as it was (`Err`); every step that
//!   touches more than one part of the project is applied to the live project only after validation, and a failure restores a
//!   pre-image. Nothing else can mutate the project: it is private to the manager and read through `&Project`.
//! * **Undo/Redo**: every committed command stores its inverse. Cheap exact inverses are used where they exist (track
//!   parameters, `delete_insert`, `delete_clip`); the rest hold everything but the clips, and the clips the command wrote
//!   (`parts`). The history is bounded by memory.
//! * **Snapshots**: [`ProjectManager::snapshot`] returns an `Arc<EngineSnapshot>`; the same `Arc` is handed out until the next
//!   commit, so the live engine and an offline render built from one snapshot see one consistent project.
//!
//! Adoption (ADR-0007 migration rule): the GUI still owns its own edit state; it is mirrored into this manager by the host and every
//! command family here is held against the UI's behaviour by differential tests. The manager is not yet the GUI's only owner.

use crate::{Command, EditError};
use std::sync::Arc;
use yamaar_core::List;
use yamaar_model::delete::{self, DeletedClip, DeletedInsert};
use yamaar_model::fx::{self, AutoPoint, AutoTarget};
use yamaar_model::ids::{ChannelId, ClipId, InsertNo, PatternId, TrackId};
use yamaar_model::inserts::{self, InsertSettings};
use yamaar_model::patterns;
use yamaar_model::rack::{self, ChannelParams, NoteRec, Output, Rack, SampleParams};
use yamaar_model::routing::{self, ChannelRef};
use yamaar_model::strip;
use yamaar_model::{autoclip, markers, midimap, takes, tempo, unassigned};
use yamaar_model::{Project, Send, TrackKind};

/// One edit of the project, in typed ids.
#[derive(Clone, Debug, PartialEq)]
pub enum ProjectCommand {
    /// Fader, pan, mute, solo of a track.
    Track(Command),
    /// Fader / pan / mute / solo of a Mixer Insert.
    SetInsertSettings {
        insert: InsertNo,
        settings: InsertSettings,
    },
    /// Route a clip through Insert `insert`.
    AssignClipInsert {
        clip: ClipId,
        insert: InsertNo,
    },
    /// Route a clip through no Insert (back to its own strip / the Master).
    ClearClipInsert {
        clip: ClipId,
    },
    /// Remove an Insert: its clips are kept (routed to no Insert), no track is deleted.
    DeleteInsert {
        insert: InsertNo,
    },
    /// Remove a clip.
    DeleteClip {
        clip: ClipId,
    },
    /// Add a send from `track` to Return `to`. Refused when it would make a routing cycle.
    AddSend {
        channel: ChannelRef,
        to: TrackId,
    },
    /// Remove send `send` of `track`.
    RemoveSend {
        channel: ChannelRef,
        send: i64,
    },
    /// Route a track's output to Return `to` (or back to the Master with `None`). Refused on a cycle or a disallowed route.
    SetTrackOutput {
        track: TrackId,
        to: Option<TrackId>,
    },
    /// A new clip playing the same pattern as `clip`, right after it (Linked Copy).
    LinkedCopy {
        clip: ClipId,
    },
    /// Several commands as ONE undo step; all or nothing (when one is refused the project is as it was).
    Batch(Vec<ProjectCommand>),
    /// A recorded host edit (see [`ProjectManager::edit`]); only ever stored in history, never passed to `apply`.
    Edit,
    /// Clone `clip`'s pattern and re-point only that clip at the clone (Make Unique).
    MakeUnique {
        clip: ClipId,
    },
    /// Effect chains, automation and side-chains (ADR-0008, family 5): atomic and validated; a side-chain that would make a loop
    /// is refused before anything changes.
    /// A hosted plug-in effect built by the host from its scan list (the scan-list gate has already been applied).
    AddHostedEffect {
        channel: ChannelRef,
        effect: yamaar_model::Effect,
    },
    /// Init Mode (ADR-0009): the stored default for creation commands.
    /// The project tempo in BPM (the validator accepts 20..=300; kept to two decimals like the header).
    SetTempo {
        bpm: f64,
    },
    /// The header's time signature (numerator 1..=16 beats per bar; denominator 2, 4, 8 or 16), JUCE `SigField` parity.
    SetTimeSignature {
        numerator: i64,
        denominator: i64,
    },
    /// The transport's Metronome button.
    SetMetronome {
        on: bool,
    },
    /// The Record menu's count-in bars (0, 1 or 2).
    SetCountIn {
        bars: i64,
    },
    /// The Record menu's MIDI "replace" recording mode.
    SetMidiReplace {
        on: bool,
    },
    /// A MIDI track's routing: its channel, input device and channel, output device and "play the input without arming".
    SetTrackMidiRouting {
        track: TrackId,
        channel: i64,
        input: String,
        input_channel: i64,
        output: String,
        monitor: bool,
    },
    /// An audio track's input: channel, stereo pair and input monitoring.
    SetTrackAudioInput {
        track: TrackId,
        channel: i64,
        stereo: bool,
        monitor: bool,
    },
    /// Rename a track (not the Master; the name may not be empty).
    RenameTrack {
        track: TrackId,
        name: String,
    },
    /// A track's colour as 0xAARRGGBB (not the Master).
    SetTrackColour {
        track: TrackId,
        colour: u32,
    },
    SetCreationMode {
        mode: yamaar_model::creation::CreationMode,
    },
    /// Folder membership (`None`: out of its folder). Refused: Master/organiser as member, a non-folder, a folder cycle.
    SetTrackParent {
        track: TrackId,
        parent: Option<TrackId>,
    },
    /// The saved Mixer Graph node positions (track, x, y); empty forgets them.
    SetGraphLayout {
        nodes: Vec<(TrackId, f64, f64)>,
    },
    AddEffect {
        channel: ChannelRef,
        kind: yamaar_model::EffectKind,
        params: Vec<f64>,
    },
    RemoveEffect {
        channel: ChannelRef,
        effect: i64,
    },
    MoveEffect {
        channel: ChannelRef,
        effect: i64,
        to: usize,
    },
    SetEffect {
        channel: ChannelRef,
        effect: i64,
        enabled: bool,
        bypassed: bool,
        params: Option<Vec<f64>>,
    },
    SetSidechain {
        channel: ChannelRef,
        effect: i64,
        source: Option<TrackId>,
    },
    /// One automation point added / moved / deleted / given a curve (the lane's other points and shapes are untouched).
    AddAutomationPoint {
        target: fx::AutoTarget,
        point: fx::AutoPoint,
    },
    MoveAutomationPoint {
        target: fx::AutoTarget,
        index: usize,
        beat: f64,
        value: f64,
    },
    DeleteAutomationPoint {
        target: fx::AutoTarget,
        index: usize,
    },
    SetAutomationPointCurve {
        target: fx::AutoTarget,
        index: usize,
        curve: fx::Curve,
    },
    SetAutomation {
        target: AutoTarget,
        points: Vec<AutoPoint>,
    },
    /// Switches off the Mute and Solo of every legacy lane (ADR-0032). Refused when none is on.
    ClearLaneMuteSolo,
    /// Channel Rack (format v22, ADR-0008). All are all-or-nothing, never delete user content, and are refused when they would
    /// add a rack problem (unknown channel/pattern, step beyond the pattern, value out of range, ...).
    AddPattern,
    DeletePattern {
        pattern: PatternId,
    },
    /// Arrangement markers (ADR-0023): named places in the song, shown on the ruler.
    AddMarker {
        beat: f64,
        name: String,
    },
    RenameMarker {
        id: i64,
        name: String,
    },
    MoveMarker {
        id: i64,
        beat: f64,
    },
    DeleteMarker {
        id: i64,
    },
    /// Automation clips (ADR-0025). `points` = `None` holds the value the control has now; `track` / `lane` = `None` / 0 choose a
    /// place. Moving, trimming, copying and deleting are the commands of every clip.
    AddAutomationClip {
        target: AutoTarget,
        name: String,
        start: f64,
        length: f64,
        points: Option<Vec<AutoPoint>>,
        track: Option<TrackId>,
        lane: i64,
    },
    SetAutomationClip {
        clip: ClipId,
        points: Vec<AutoPoint>,
    },
    /// Points an automation clip at another control.
    RetargetAutomationClip {
        clip: ClipId,
        target: AutoTarget,
        name: String,
    },
    /// Moves a control to a value from 0 to 1 (a knob of a hardware controller does): fader, pan, send level or effect knob.
    SetControl {
        target: AutoTarget,
        value: f64,
    },
    /// The tempo track (ADR-0026): the tempo from `beat` on, a new change or a new value for the one that stands there. The tempo at
    /// the start of the song is `SetTempo`.
    SetTempoChange {
        beat: f64,
        bpm: f64,
    },
    MoveTempoChange {
        from: f64,
        to: f64,
    },
    DeleteTempoChange {
        beat: f64,
    },
    /// Takes (ADR-0027): plays `take` of a group from `from` to `to`; the clips of the group are built again.
    ChooseTake {
        group: i64,
        take: i64,
        from: f64,
        to: f64,
    },
    RenameTake {
        group: i64,
        take: i64,
        name: String,
    },
    DeleteTake {
        group: i64,
        take: i64,
    },
    /// Keeps what is chosen as ordinary clips and forgets the other takes.
    FlattenTakes {
        group: i64,
    },
    /// Clips without a track (ADR-0030): puts them on a track that fits, moved by `by` beats together. All or none.
    AssignClips {
        clips: Vec<i64>,
        track: TrackId,
        by: f64,
    },
    /// The same on a new track of their kind, called `name` or as the deleted track they come from.
    AssignClipsToNewTrack {
        clips: Vec<i64>,
        name: Option<String>,
    },
    /// MIDI learn (ADR-0028): a knob of a hardware controller moves a control of the project; `None` takes the knob away.
    SetMidiKnob {
        target: AutoTarget,
        knob: Option<yamaar_model::midimap::Knob>,
    },
    /// Sets the swing of a pattern's steps (0 = straight, 1 = every second step half a step late).
    SetPatternSwing {
        pattern: PatternId,
        swing: f64,
    },
    RenamePattern {
        pattern: PatternId,
        name: String,
    },
    SetPatternSteps {
        pattern: PatternId,
        steps: usize,
    },
    /// `Some((velocity 1..127, on))` sets a step, `None` clears it.
    SetStep {
        pattern: PatternId,
        channel: ChannelId,
        step: usize,
        state: Option<(i64, bool)>,
    },
    SetNotes {
        pattern: PatternId,
        channel: ChannelId,
        notes: Vec<NoteRec>,
    },
    AddChannel {
        name: String,
        source: String,
        colour: u32,
        /// The project asset id a `source == "sample"` channel plays (ADR-0016); ignored for every other source.
        sample: Option<String>,
    },
    /// A Sample channel (ADR-0016) for an audio file the project does not know yet: the asset is listed and the channel made as
    /// ONE step. They cannot be two steps: an asset no clip or channel uses is pruned at the next view sync, so listing it first
    /// would lose it before the channel exists. Refused (nothing changes) when the asset id is taken by a different file.
    AddSampleChannel {
        name: String,
        colour: u32,
        asset: yamaar_model::Asset,
    },
    /// A Channel Rack channel that plays a hosted instrument plug-in (its effect record, as `AddHostedEffect` takes it).
    AddPluginChannel {
        plugin: Box<yamaar_model::Effect>,
        colour: u32,
    },
    DeleteChannel {
        channel: ChannelId,
    },
    SetChannel {
        channel: ChannelId,
        params: ChannelParams,
    },
    /// A sample channel's own start/length/gain/root (ADR-0016); not which asset it plays.
    SetSampleParams {
        channel: ChannelId,
        params: SampleParams,
    },
    SetChannelOutput {
        channel: ChannelId,
        output: Output,
    },
    /// Replace the whole rack (the result of a rack gesture of the view). Refused when it adds a problem.
    SetRack {
        rack: Box<Rack>,
    },
    /// Insert a new track at `index` of the track list (clamped). Refused for an id that is not new and positive, a second
    /// Master, or a parent folder that does not exist.
    AddTrack {
        index: usize,
        track: Box<yamaar_model::Track>,
    },
    /// Delete a track AND the clips on it (ADR-0004's explicit second command; `DeleteTrack` keeps the clips).
    DeleteTrackAndClips {
        track: TrackId,
    },
    /// Delete a track; its clips become Unassigned content (ADR-0004). See `yamaar_model::delete::delete_track`.
    DeleteTrack {
        track: TrackId,
    },
    /// Gesture commands (ADR-0012): what a Studio gesture changed, named by what it is. Each is validated and atomic;
    /// the view proposes, the manager checks (see `derive`). New clips (ids not in the project yet; a track that exists or Unassigned;
    /// finite start >= 0 and length > 0).
    AddClips {
        clips: Vec<yamaar_model::Clip>,
    },
    /// Remove clips by id (every id must exist). Assets are NOT touched here: see `SetAssets`.
    RemoveClips {
        clips: Vec<i64>,
    },
    /// The notes, controller events and program changes of one MIDI clip (the Piano Roll gesture): pitch 0..=127, velocity 0..=127 (the model's MIDI scale),
    /// finite start >= 0, length > 0 for every note that changed.
    SetClipMidi {
        clip: i64,
        notes: List<yamaar_model::Note>,
        controls: List<yamaar_model::ControlEvent>,
        programs: List<yamaar_model::ProgramEvent>,
    },
    /// Replace tracks that exist (matched by id; same kind; the Master keeps its role) with edited versions: height, folder
    /// state, icon, lane view, freeze, effects and sends as the gesture left them. All or nothing.
    SetTracks {
        tracks: Vec<yamaar_model::Track>,
    },
    /// Remove tracks by id (they must exist; never the Master). Clips on them are handled by `RemoveClips` / `SetClips`.
    RemoveTracks {
        tracks: Vec<i64>,
    },
    /// The order of the non-Master tracks (a permutation of the ids that exist). The Master keeps its place.
    SetTrackOrder {
        order: Vec<i64>,
    },
    /// The asset list as a gesture left it (a bounce, a freeze, an Audio Editor edit added assets; the last clip of an asset
    /// removed it). Refused when it would leave a clip pointing at an asset that is not listed, or duplicate an asset id.
    SetAssets {
        assets: Vec<yamaar_model::Asset>,
    },
    /// The project settings (loop, snap, zoom, selection ...). Refused outside the validator's ranges (tempo 20..=300, ...).
    SetSettings {
        settings: Box<yamaar_model::Settings>,
    },
    /// legacy lane headers, stand-alone Mixer Insert records and Insert channels as a gesture left them.
    SetBeatLabData {
        lanes: Vec<yamaar_model::LaneInfo>,
        inserts: Vec<yamaar_model::inserts::InsertRec>,
        insert_channels: Vec<yamaar_model::Track>,
    },
    /// Keys of the project's open data (everything the model does not interpret): set these, remove those.
    SetRawKeys {
        set: Vec<(String, yamaar_core::Value)>,
        remove: Vec<String>,
    },
    /// The order of the clip list (a permutation of the ids that exist).
    SetClipOrder {
        order: Vec<i64>,
    },
    /// Name, notes, id, version, modified stamp and the open-file markers of the project.
    SetProjectInfo {
        version: i64,
        id: String,
        name: String,
        notes: String,
        modified: String,
        has_arrangement: bool,
        warnings: Vec<String>,
    },
    /// Replace clips that exist (matched by id) with edited versions: move, resize, trim, notes, routing. Atomic: every clip is
    /// checked first (known id, same kind, finite start >= 0 and length > 0, a track that exists or Unassigned) and none is
    /// changed when one is refused.
    SetClips {
        clips: Vec<yamaar_model::Clip>,
    },
}

/// Why a command was not committed. The project is unchanged.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum CommandError {
    Edit(EditError),
    NoSuchClip(i64),
    NoSuchTrack(i64),
    /// The model refused (message says why).
    Refused(String),
    /// The route would make a cycle.
    Cycle {
        from: i64,
        to: i64,
    },
}

impl std::fmt::Display for CommandError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            CommandError::Edit(e) => write!(f, "{e:?}"),
            CommandError::NoSuchClip(i) => write!(f, "No clip {i}."),
            CommandError::NoSuchTrack(i) => write!(f, "No track {i}."),
            CommandError::Refused(m) => write!(f, "{m}"),
            CommandError::Cycle { from, to } => {
                write!(
                    f,
                    "Routing {from} to {to} would make a loop. Nothing changed."
                )
            }
        }
    }
}

/// The refusal of a route that would make a loop. `Cycle` names two tracks; an Insert is named in words.
fn cycle(from: ChannelRef, to: ChannelRef) -> CommandError {
    match (from, to) {
        (ChannelRef::TrackStrip(from), ChannelRef::TrackStrip(to)) => {
            CommandError::Cycle { from, to }
        }
        _ => CommandError::Refused(format!(
            "Routing {from} to {to} would make a loop. Nothing changed."
        )),
    }
}

impl From<EditError> for CommandError {
    fn from(e: EditError) -> Self {
        CommandError::Edit(e)
    }
}

/// An immutable view of the project at one revision, shared with the engine (live) and the offline renderer.
#[derive(Debug)]
pub struct EngineSnapshot {
    pub revision: u64,
    project: Project,
}

impl EngineSnapshot {
    pub fn project(&self) -> &Project {
        &self.project
    }
}

#[derive(Debug)]
enum Inverse {
    Track(Command),
    Insert(DeletedInsert),
    Clip(DeletedClip),
    /// How to turn the project after the command back into the one before it (a [`Delta`]); redo uses the opposite delta.
    Delta(Box<Delta>, Box<Delta>),
    /// The parts a gesture touched, before it and after it.
    Parts(Box<Parts>, Box<Parts>),
}

/// The difference between two projects, stored from the side of the clip list: clips are by far the largest part of a project, so
/// only the clips that differ are kept; everything else (tracks, Inserts, assets, raw data) is small and kept whole. Applying it to
/// the project it was made from the other side of reproduces the target exactly. Memory per undo step is proportional to what the
/// command changed, not to the size of the project.
#[derive(Debug)]
struct Delta {
    /// The target project with an empty clip list.
    rest: Project,
    /// Clips the target keeps from the source up to this index.
    common: usize,
    /// (index, clip) of clips below `common` that differ.
    changed: Vec<(usize, yamaar_model::Clip)>,
    /// The target's clips from `common` on.
    tail: Vec<yamaar_model::Clip>,
}

impl Delta {
    /// The delta that turns `from` into `to`.
    fn between(from: &Project, to: &Project) -> Delta {
        let common = from.clips.len().min(to.clips.len());
        let changed = (0..common)
            .filter(|i| from.clips[*i] != to.clips[*i])
            .map(|i| (i, to.clips[i].clone()))
            .collect();
        Delta {
            rest: to.clone_without_clips(),
            common,
            changed,
            tail: to.clips[common..].to_vec(),
        }
    }

    fn approx_bytes(&self) -> usize {
        self.rest.approx_bytes()
            + self
                .changed
                .iter()
                .map(|(_, c)| yamaar_model::project::approx_clip_bytes(c))
                .sum::<usize>()
            + self
                .tail
                .iter()
                .map(yamaar_model::project::approx_clip_bytes)
                .sum::<usize>()
    }

    fn apply(&self, p: &mut Project) {
        let mut clips = std::mem::take(&mut p.clips);
        clips.truncate(self.common);
        for (i, c) in &self.changed {
            if let Some(slot) = clips.get_mut(*i) {
                *slot = c.clone();
            }
        }
        clips.extend(self.tail.iter().cloned());
        *p = self.rest.clone();
        p.clips = clips;
    }
}

/// Clip id -> its first index (a project may hold thousands of clips: commands must not scan the list once per clip).
fn clip_places(clips: &[yamaar_model::Clip]) -> std::collections::HashMap<i64, usize> {
    let mut places = std::collections::HashMap::with_capacity(clips.len());
    for (i, c) in clips.iter().enumerate() {
        places.entry(c.id).or_insert(i);
    }
    places
}

/// Puts `clips` in the order of the ids in `order` (ids that name no clip are skipped; a clip `order` does not name is kept
/// behind the named ones, in its old relative order). Linear.
fn reorder_clips(clips: &mut Vec<yamaar_model::Clip>, order: &[i64]) {
    let mut at: std::collections::HashMap<i64, std::collections::VecDeque<usize>> =
        std::collections::HashMap::with_capacity(clips.len());
    for (i, c) in clips.iter().enumerate() {
        at.entry(c.id).or_default().push_back(i);
    }
    let mut old: Vec<Option<yamaar_model::Clip>> =
        std::mem::take(clips).into_iter().map(Some).collect();
    clips.reserve(old.len());
    for id in order {
        if let Some(c) = at
            .get_mut(id)
            .and_then(std::collections::VecDeque::pop_front)
            .and_then(|i| old[i].take())
        {
            clips.push(c);
        }
    }
    clips.extend(old.into_iter().flatten());
}

#[derive(Debug)]
struct Step {
    command: ProjectCommand,
    inverse: Inverse,
    /// Estimated memory the step holds (see [`Delta::approx_bytes`]); the history budget counts these.
    bytes: usize,
}

impl Step {
    fn is_parts(&self) -> bool {
        matches!(self.inverse, Inverse::Parts(..))
    }

    /// Whether the step holds less than a whole-project delta.
    fn is_sparse(&self) -> bool {
        !matches!(self.inverse, Inverse::Delta(..))
    }
}

impl Inverse {
    /// The inverse a whole project before and after a step gives.
    fn delta(pre: &Project, now: &Project) -> Inverse {
        Inverse::Delta(
            Box::new(Delta::between(now, pre)),
            Box::new(Delta::between(pre, now)),
        )
    }

    /// Takes the step back on a project that holds its result.
    fn take_back(&self, p: &mut Project) {
        match self {
            Inverse::Track(c) => {
                let _ = c.apply(p);
            }
            Inverse::Insert(d) => delete::restore_insert(p, d),
            Inverse::Clip(d) => delete::restore_clip(p, d),
            Inverse::Delta(back, _) => back.apply(p),
            Inverse::Parts(before, _) => before.apply(p),
        }
    }

    fn approx_bytes(&self) -> usize {
        match self {
            Inverse::Track(_) | Inverse::Insert(_) | Inverse::Clip(_) => 16 << 10,
            Inverse::Delta(a, b) => a.approx_bytes() + b.approx_bytes(),
            Inverse::Parts(a, b) => a.approx_bytes() + b.approx_bytes(),
        }
    }
}

/// What the manager tells its observers after a commit, undo or redo.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Change {
    Committed(u64),
    Undone(u64),
    Redone(u64),
}

#[derive(Debug)]
pub struct ProjectManager {
    project: Project,
    undo: Vec<Step>,
    redo: Vec<Step>,
    max: usize,
    budget: Option<usize>,
    revision: u64,
    typed: u64,
    derived: u64,
    epoch: u64,
    unnamed: u64,
    snapshot: Option<Arc<EngineSnapshot>>,
    events: Vec<Change>,
    /// The typed commands `propose` applied since the last `record_step` (they name the step).
    pending: Vec<ProjectCommand>,
    /// The undo depth of the state last written to (or loaded from) the project's file: `Some(depth)` means "the project is
    /// saved exactly when `undo.len()` equals it". `None` when that state can no longer be reached by undo and redo (a new
    /// step was recorded after undoing past it, its step was trimmed, or the project was replaced). This is the history's
    /// own identity, not a flag that any edit or undo toggles.
    saved_depth: Option<usize>,
    open: Option<Open>,
    /// Set once the history had to be converted because clips changed with no step recording it: positions and ids may then
    /// disagree between steps, so later steps are recorded whole, as deltas, until another project is loaded.
    whole_only: bool,
    /// How often the history has been converted (test support).
    conversions: u64,
}

pub mod derive;
mod log;
mod parts;

use parts::{Parts, Touch};

/// The step being recorded: how to get back to the project as it was when it began.
#[derive(Debug)]
struct Open {
    start: Start,
    /// Debug builds keep a whole copy as well and check that the sparse parts give exactly it.
    #[cfg(debug_assertions)]
    check: Project,
}

#[derive(Debug)]
enum Start {
    Parts(Box<Parts>),
    /// Something happened that the parts cannot hold.
    Whole(Box<Project>),
}

impl ProjectManager {
    fn check_clip_geometry(p: &Project, c: &yamaar_model::Clip) -> Result<(), CommandError> {
        if !(c.start.is_finite() && c.start >= 0.0 && c.length.is_finite() && c.length > 0.0) {
            return Err(CommandError::Refused(format!(
                "clip {} needs a start of 0 or more and a length above 0",
                c.id
            )));
        }
        if c.track_id != -1 && p.track(c.track_id).is_none() {
            return Err(CommandError::NoSuchTrack(c.track_id));
        }
        Ok(())
    }

    /// A manager whose undo history is bounded by MEMORY (a budget from the machine's available memory), not by a step count.
    pub fn new(project: Project) -> ProjectManager {
        ProjectManager::with_budget(project, yamaar_core::capacity::history_budget_bytes())
    }

    /// Undo history bounded by an explicit byte budget (estimated sizes; the newest step is always kept).
    pub fn with_budget(project: Project, budget_bytes: usize) -> ProjectManager {
        let mut m = ProjectManager::with_limit(project, usize::MAX);
        m.budget = Some(budget_bytes);
        m
    }

    /// Drops the oldest steps while the history is over its budget or its step count (the newest step always stays).
    fn trim_undo(&mut self) {
        let mut total: usize = self.undo.iter().map(|s| s.bytes).sum();
        while self.undo.len() > 1
            && (self.undo.len() > self.max || self.budget.is_some_and(|b| total > b))
        {
            total -= self.undo.remove(0).bytes;
            // the oldest step is gone: every depth moves down by one, and the saved state is lost when it was the oldest one
            self.saved_depth = self.saved_depth.and_then(|d| d.checked_sub(1));
        }
    }

    /// Pushes a new step on the undo list. Redo is cleared; a saved state that lay on the cleared redo branch (deeper than the
    /// current depth) can no longer be reached, so it is forgotten.
    fn push_step(&mut self, step: Step) {
        self.redo.clear();
        if self.saved_depth.is_some_and(|d| d > self.undo.len()) {
            self.saved_depth = None;
        }
        self.undo.push(step);
        self.trim_undo();
    }

    /// Whether the project differs from the state last saved (or loaded). Edits that are not yet a recorded step count as
    /// changes, and so does a state reached by undo or redo that is not the saved one.
    pub fn is_modified(&self) -> bool {
        !self.pending.is_empty() || self.saved_depth != Some(self.undo.len())
    }

    /// The current state is now the saved one (a successful save, or the file the project was read from).
    pub fn mark_saved(&mut self) {
        self.saved_depth = Some(self.undo.len());
        self.pending.clear();
    }

    /// The project is not the state of any file (a recovered copy, a project that has never been saved): it stays modified
    /// until it is saved, however undo and redo move.
    pub fn mark_unsaved(&mut self) {
        self.saved_depth = None;
    }

    /// Undo history bounded by a step count (tests and callers that want exactly that).
    pub fn with_limit(project: Project, max: usize) -> ProjectManager {
        ProjectManager {
            budget: None,
            project,
            undo: Vec::new(),
            redo: Vec::new(),
            max: max.max(1),
            revision: 0,
            typed: 0,
            derived: 0,
            epoch: 0,
            unnamed: 0,
            snapshot: None,
            events: Vec::new(),
            pending: Vec::new(),
            saved_depth: Some(0),
            open: None,
            whole_only: false,
            conversions: 0,
        }
    }

    pub fn project(&self) -> &Project {
        &self.project
    }
    /// How many typed commands were applied successfully (a test asserts a family uses the typed path through it).
    pub fn typed_count(&self) -> u64 {
        self.typed
    }
    /// How many commands were derived from view gestures and applied (`propose`); not counted in `typed_count`.
    pub fn derived_count(&self) -> u64 {
        self.derived
    }
    /// Moves whenever the host REPLACES the project (`load`, `replace`): anything a view kept as "the project I showed" is then stale.
    pub fn epoch(&self) -> u64 {
        self.epoch
    }
    /// How many undo steps were recorded WITHOUT a typed command to name them (a change made to the project by something that
    /// does not go through `propose` / `apply`); a test asserts it stays 0 for a family of gestures.
    pub fn unnamed_steps(&self) -> u64 {
        self.unnamed
    }
    pub fn revision(&self) -> u64 {
        self.revision
    }
    /// The command of the newest undo step (`Edit` = a write of the Studio's view that is not a typed command yet).
    pub fn last_command(&self) -> Option<&ProjectCommand> {
        self.undo.last().map(|s| &s.command)
    }
    pub fn can_undo(&self) -> bool {
        !self.undo.is_empty()
    }
    pub fn can_redo(&self) -> bool {
        !self.redo.is_empty()
    }
    pub fn depth(&self) -> usize {
        self.undo.len()
    }

    /// The immutable snapshot of the current revision (the same `Arc` until the next change).
    pub fn snapshot(&mut self) -> Arc<EngineSnapshot> {
        if let Some(s) = &self.snapshot {
            if s.revision == self.revision {
                return s.clone();
            }
        }
        let s = Arc::new(EngineSnapshot {
            revision: self.revision,
            project: self.project.clone(),
        });
        self.snapshot = Some(s.clone());
        s
    }

    /// Changes since the last call.
    pub fn take_events(&mut self) -> Vec<Change> {
        std::mem::take(&mut self.events)
    }

    /// Replaces the project (a file was opened): history is cleared.
    pub fn load(&mut self, p: Project) {
        self.project = p;
        self.epoch += 1;
        self.undo.clear();
        self.redo.clear();
        self.saved_depth = Some(0);
        self.pending.clear();
        self.open = None;
        self.whole_only = false;
        self.revision += 1;
        self.push_event(Change::Committed(self.revision));
    }

    /// A change the host makes to the project (a finished recording, a freeze, a bounce) as TYPED, validated
    /// commands (ADR-0012): `f` works on a copy; the difference is derived, validated and applied all or nothing; ONE undo step
    /// named by those commands. `Err` (nothing changed) when a command or the validator refuses the result.
    ///
    /// The step is begun BEFORE the change is applied, so the change counts as recorded and the rest of the history stays as
    /// it is.
    pub fn edit_checked<R>(
        &mut self,
        f: impl FnOnce(&mut Project) -> R,
    ) -> Result<(R, bool), CommandError> {
        let base = self.project.clone();
        let mut proposal = base.clone();
        let r = f(&mut proposal);
        let cmds = derive::derive_checked(&base, &proposal)?;
        if self.open.is_some() {
            // a gesture is being recorded: it takes this change in as well, so it keeps a whole copy, and so does this step
            self.keep_whole();
            let cmds = self.apply_derived(cmds, &proposal)?;
            let changed = !cmds.is_empty() && self.record_step(base);
            return Ok((r, changed));
        }
        drop(base);
        self.begin_step();
        match self.apply_derived(cmds, &proposal) {
            Ok(done) if !done.is_empty() => Ok((r, self.end_step())),
            other => {
                // nothing was applied (a refused change is rolled back): no step, and nothing left open
                self.drop_step();
                other.map(|_| (r, false))
            }
        }
    }

    /// A change that is NOT an edit of the user's work (a plug-in's live state captured before a save, the notes text, the
    /// version stamp a confirmed upgrade writes): the same derivation and validation as [`ProjectManager::edit_checked`], NO
    /// undo step. `Err` (nothing changed) when a command or the validator refuses the result.
    pub fn maintain<R>(&mut self, f: impl FnOnce(&mut Project) -> R) -> Result<R, CommandError> {
        let base = self.project.clone();
        let mut proposal = base.clone();
        let r = f(&mut proposal);
        self.apply_derived(derive::derive_checked(&base, &proposal)?, &proposal)?;
        self.pending.clear();
        Ok(r)
    }

    /// Forgets (and returns) the commands `propose` applied since the last step was recorded.
    pub fn take_pending(&mut self) -> Vec<ProjectCommand> {
        std::mem::take(&mut self.pending)
    }

    /// Records ONE undo step from `pre` (the project as it was when a gesture began) to the project as it is now. Nothing is
    /// recorded when they are equal. A new step clears redo.
    pub fn record_step(&mut self, pre: Project) -> bool {
        if self.project == pre {
            self.pending.clear();
            return false;
        }
        let inverse = Inverse::delta(&pre, &self.project);
        let pending = std::mem::take(&mut self.pending);
        let command = match pending.len() {
            0 => Self::classify(&pre, &self.project),
            1 => pending.into_iter().next().unwrap_or(ProjectCommand::Edit),
            _ => ProjectCommand::Batch(pending),
        };

        if command == ProjectCommand::Edit {
            self.unnamed += 1;
        }
        self.commit_step(command, inverse);
        true
    }

    fn commit_step(&mut self, command: ProjectCommand, inverse: Inverse) {
        let bytes = inverse.approx_bytes();
        self.push_step(Step {
            command,
            inverse,
            bytes,
        });
        self.push_event(Change::Committed(self.revision));
    }

    /// Starts recording one undo step from the project as it is now (nothing happens when one is already being recorded).
    /// Only what the following commands touch is copied. Close it with [`ProjectManager::end_step`] or
    /// [`ProjectManager::drop_step`].
    pub fn begin_step(&mut self) {
        if self.open.is_none() {
            self.open = Some(Open {
                start: if self.whole_only {
                    Start::Whole(Box::new(self.project.clone()))
                } else {
                    Start::Parts(Box::new(Parts::new(&self.project)))
                },
                #[cfg(debug_assertions)]
                check: self.project.clone(),
            });
        }
    }

    /// Test support: (undo and redo steps held as whole-project deltas, how often the history has been converted to them).
    #[doc(hidden)]
    pub fn history_form(&self) -> (usize, u64) {
        let whole = self
            .undo
            .iter()
            .chain(&self.redo)
            .filter(|s| !s.is_sparse());
        (whole.count(), self.conversions)
    }

    /// Test support: the estimated memory the history holds.
    #[doc(hidden)]
    pub fn history_bytes(&self) -> usize {
        self.undo.iter().chain(&self.redo).map(|s| s.bytes).sum()
    }

    pub fn step_open(&self) -> bool {
        self.open.is_some()
    }

    /// Records ONE undo step from where [`ProjectManager::begin_step`] was to the project now; false (and nothing recorded)
    /// when they are equal or no step was begun. The same result as [`ProjectManager::record_step`] with a copy taken there.
    pub fn end_step(&mut self) -> bool {
        let Some(open) = self.open.take() else {
            return false;
        };
        let mut before = match open.start {
            Start::Whole(pre) => return self.record_step(*pre),
            Start::Parts(before) => before,
        };
        #[cfg(debug_assertions)]
        {
            let mut back = self.project.clone();
            before.apply(&mut back);
            assert!(
                back == open.check
                    && back.lanes_bypassed == open.check.lanes_bypassed
                    && back.beat_lab_resolved == open.check.beat_lab_resolved,
                "the parts of an undo step do not give the project back"
            );
        }
        before.prune(&self.project);
        if !before.differs(&self.project) {
            self.pending.clear();
            return false;
        }
        if self.pending.is_empty() {
            // nothing names the step: the difference between two whole projects does
            let mut pre = self.project.clone();
            before.apply(&mut pre);
            return self.record_step(pre);
        }
        let mut pending = std::mem::take(&mut self.pending);
        let command = match pending.len() {
            1 => pending.pop().unwrap_or(ProjectCommand::Edit),
            _ => ProjectCommand::Batch(pending),
        };
        let after = before.mirror(&self.project);
        self.commit_step(command, Inverse::Parts(before, Box::new(after)));
        true
    }

    /// Stops recording without a step. What was changed meanwhile stays, and no longer counts as part of any step.
    pub fn drop_step(&mut self) {
        let Some(open) = self.open.take() else {
            return;
        };
        match open.start {
            Start::Whole(pre) => {
                if *pre != self.project {
                    self.make_whole(*pre);
                }
            }
            Start::Parts(mut before) => {
                // only clips need care: a delta puts everything else back anyway
                before.prune(&self.project);
                if before.holds_clips() {
                    let mut pre = self.project.clone();
                    before.apply(&mut pre);
                    self.make_whole(pre);
                }
            }
        }
    }

    /// The end of a gesture whose later frames were dropped by [`ProjectManager::drop_step`] because its one step was
    /// recorded at its first frame: what they changed belongs to that step (its undo restores everything but the clips
    /// whole), so nothing is left waiting for a step of its own. The caller vouches that the gesture recorded its step,
    /// that nothing else changed the project since, and that no dropped frame wrote a clip: a later movement that writes
    /// one (the audio clip's Insert selector) goes through [`ProjectManager::apply_continuation`], which puts it in the
    /// step itself.
    pub fn absorb_continuation(&mut self) {
        let newest_is_sparse = self.undo.last().is_some_and(Step::is_sparse);
        if self.open.is_some() || !self.redo.is_empty() || !newest_is_sparse {
            return;
        }
        // saved while the gesture was going on: that state is no longer what this step leads to
        if !self.pending.is_empty() && self.saved_depth == Some(self.undo.len()) {
            self.saved_depth = None;
        }
        self.pending.clear();
    }

    /// The open step keeps a whole copy of the project it began from, instead of parts of it.
    fn keep_whole(&mut self) {
        if let Some(open) = &mut self.open {
            if let Start::Parts(before) = &open.start {
                let mut pre = self.project.clone();
                before.apply(&mut pre);
                open.start = Start::Whole(Box::new(pre));
            }
        }
    }

    /// Before commands that no undo step will record. With a step being recorded they are simply part of it. A delta keeps
    /// and restores clips by their place in the list, a step of parts by their id, so a change of clips that no step records
    /// turns the history into deltas; any other change needs nothing, both restore everything else whole.
    fn before_foreign_change(&mut self, cmds: &[ProjectCommand]) {
        if self.open.is_some() {
            self.keep_whole();
            return;
        }
        let mut touch = Touch::default();
        let known = cmds.iter().all(|c| touch.add(&self.project, c));
        if (!known || touch.clips()) && self.undo.iter().chain(&self.redo).any(Step::is_sparse) {
            self.make_whole(self.project.clone());
        }
    }

    /// Before the project may be changed in any way at all.
    fn before_replacing(&mut self) {
        if self.open.is_some() {
            self.keep_whole();
        } else if self.undo.iter().chain(&self.redo).any(Step::is_sparse) {
            self.make_whole(self.project.clone());
        }
    }

    /// Turns every step of parts into the whole-project delta that would have been recorded in its place. `base` is the
    /// project before the change that calls for it.
    fn make_whole(&mut self, base: Project) {
        self.whole_only = true;
        self.conversions += 1;
        let of_parts = Step::is_parts;
        if let Some(lowest) = self.undo.iter().position(of_parts) {
            // two working copies walk down the history together: `post` of each step and `pre` of it
            let mut post = base.clone();
            let mut pre = base.clone();
            for step in self.undo[lowest..].iter_mut().rev() {
                match &step.inverse {
                    Inverse::Parts(before, _) => {
                        before.apply(&mut pre);
                        let whole = Inverse::delta(&pre, &post);
                        before.apply(&mut post);
                        step.inverse = whole;
                        step.bytes = step.inverse.approx_bytes();
                    }
                    other => {
                        other.take_back(&mut pre);
                        other.take_back(&mut post);
                    }
                }
            }
        }
        if let Some(lowest) = self.redo.iter().position(of_parts) {
            let mut pre = base.clone();
            let mut post = base;
            for step in self.redo[lowest..].iter_mut().rev() {
                match &step.inverse {
                    Inverse::Parts(before, after) => {
                        // what the step's undo restores, so that a part taken over from a later change goes back too
                        before.apply(&mut pre);
                        after.apply(&mut post);
                        let whole = Inverse::delta(&pre, &post);
                        after.apply(&mut pre);
                        step.inverse = whole;
                        step.bytes = step.inverse.approx_bytes();
                    }
                    Inverse::Delta(_, forward) => {
                        forward.apply(&mut pre);
                        forward.apply(&mut post);
                    }
                    _ => {
                        let _ = Self::run_child(&mut pre, &step.command);
                        let _ = Self::run_child(&mut post, &step.command);
                    }
                }
            }
        }
        self.trim_undo();
    }

    /// [`ProjectManager::run`] for a command of a gesture, which records nothing of its own: all or nothing, copying only
    /// what the command touches.
    fn run_in_gesture(&mut self, c: &ProjectCommand) -> Result<(), CommandError> {
        if self.open.is_none() {
            self.before_foreign_change(std::slice::from_ref(c));
        }
        // a fader, a pan, a knob or a rack step being dragged: one value changes in place, no clip is written and a bad
        // value is refused before anything changes, so there is nothing to copy (an open step already holds everything
        // but the clips)
        if matches!(
            c,
            ProjectCommand::Track(_)
                | ProjectCommand::SetInsertSettings { .. }
                | ProjectCommand::SetEffect { .. }
                | ProjectCommand::SetStep { .. }
                | ProjectCommand::SetChannel { .. }
        ) {
            return Self::run_child(&mut self.project, c);
        }
        if !Touch::default().add(&self.project, c) {
            // `run` copies the whole project itself: a copy made here for rolling back would not be used
            self.keep_whole();
            return self.run(c).map(|_| ());
        }
        let mut rollback = Parts::new(&self.project);
        let held = rollback.capture(&self.project, c) && {
            match self.open.as_mut().map(|o| &mut o.start) {
                Some(Start::Parts(before)) => before.capture(&self.project, c),
                _ => true,
            }
        };
        if !held {
            self.keep_whole();
            return self.run(c).map(|_| ());
        }
        Self::run_child(&mut self.project, c).inspect_err(|_| rollback.apply(&mut self.project))
    }

    /// Names a finished gesture: when only existing clips changed (same ids in the same order, nothing else) it is a
    /// [`ProjectCommand::SetClips`] of the changed clips, which applied to `pre` gives `now`; otherwise a host `Edit`.
    fn classify(pre: &Project, now: &Project) -> ProjectCommand {
        if let Some(c) = Self::classify_added_track(pre, now) {
            return c;
        }
        if let Some(c) = Self::classify_rack(pre, now) {
            return c;
        }
        let same_ids = pre.clips.len() == now.clips.len()
            && pre.clips.iter().zip(&now.clips).all(|(a, b)| a.id == b.id);
        if same_ids && pre.clone_without_clips() == now.clone_without_clips() {
            let clips: Vec<_> = pre
                .clips
                .iter()
                .zip(&now.clips)
                .filter(|(a, b)| a != b)
                .map(|(_, b)| b.clone())
                .collect();
            if !clips.is_empty() {
                return ProjectCommand::SetClips { clips };
            }
        }
        ProjectCommand::Edit
    }

    /// `SetRack` when only the Channel Rack differs between `pre` and `now`.
    fn classify_rack(pre: &Project, now: &Project) -> Option<ProjectCommand> {
        let rack = Rack::read(&now.raw)?;
        if Rack::read(&pre.raw).as_ref() == Some(&rack) {
            return None;
        }
        let mut probe = pre.clone();
        rack.write(&mut probe.raw);
        (probe == *now).then(|| ProjectCommand::SetRack {
            rack: Box::new(rack),
        })
    }

    /// `AddTrack` when `now` is `pre` plus exactly one new track (clips and everything else equal).
    fn classify_added_track(pre: &Project, now: &Project) -> Option<ProjectCommand> {
        if now.tracks.len() != pre.tracks.len() + 1 || now.clips != pre.clips {
            return None;
        }
        let index = (0..now.tracks.len()).find(|i| pre.tracks.get(*i) != now.tracks.get(*i))?;
        let mut rest = now.tracks.clone();
        let track = rest.remove(index);
        if rest != pre.tracks {
            return None;
        }
        let strip = |p: &Project| {
            let mut q = p.clone_without_clips();
            q.tracks.clear();
            q
        };
        (strip(pre) == strip(now)).then(|| ProjectCommand::AddTrack {
            index,
            track: Box::new(track),
        })
    }

    /// Forgets undo and redo (a project was opened or created); the project and the revision are kept.
    pub fn clear_history(&mut self) {
        self.undo.clear();
        self.redo.clear();
        self.saved_depth = Some(0);
        self.pending.clear();
        self.open = None;
        self.whole_only = false;
    }

    fn push_event(&mut self, c: Change) {
        if self.events.len() >= 1024 {
            self.events.drain(..512);
        }
        self.events.push(c);
    }

    /// TEST SUPPORT ONLY (a unit test plays the view's write to exercise `record_step`): production code never has `&mut Project`;
    /// it uses commands, `edit_checked` or `maintain`. The revision moves at the call.
    #[doc(hidden)]
    pub fn project_mut(&mut self) -> &mut Project {
        // anything may be written: take the whole history over
        self.before_replacing();
        self.revision += 1;
        self.push_event(Change::Committed(self.revision));
        &mut self.project
    }

    /// Applies `c` atomically like [`ProjectManager::apply`] but records NO step: for a command made while a gesture is open
    /// (a fader drag sends one per mouse move). The caller records ONE step for the gesture with [`ProjectManager::record_step`]
    /// from the project as it was when the gesture began.
    pub fn apply_in_gesture(&mut self, c: ProjectCommand) -> Result<(), CommandError> {
        self.run_in_gesture(&c)?;
        self.typed += 1;
        // a gesture sends one per mouse move: the step is named by the LAST command for each (kind, track)
        let key = |c: &ProjectCommand| match c {
            ProjectCommand::Track(t) => Some((std::mem::discriminant(t), t.track())),
            _ => None,
        };
        if let Some(k) = key(&c) {
            self.pending.retain(|p| key(p) != Some(k));
        }
        let moved = |c: &ProjectCommand| match c {
            ProjectCommand::SetControl { target, .. } => Some((0, *target)),
            ProjectCommand::SetAutomation { target, .. } => Some((1, *target)),
            _ => None,
        };
        if let Some(k) = moved(&c) {
            self.pending.retain(|p| moved(p) != Some(k));
        }
        self.pending.push(c);
        self.revision += 1;
        self.push_event(Change::Committed(self.revision));
        Ok(())
    }

    /// Replaces the project (it was read again from its file, or the host rebuilt it) and KEEPS undo and redo: callers that
    /// open a different project call [`ProjectManager::clear_history`] too.
    pub fn replace(&mut self, p: Project) {
        self.before_replacing();
        self.project = p;
        self.epoch += 1;
        self.saved_depth = None;
        self.revision += 1;
        self.push_event(Change::Committed(self.revision));
    }

    /// Validates, applies and records `c` as a step of its own. On `Err` the project, the history and the revision are untouched.
    ///
    /// With a step being recorded, what that one changed so far stays as part of no step (as [`ProjectManager::drop_step`] leaves
    /// it) and the recording goes on after `c`: no change is ever in two steps.
    pub fn apply(&mut self, c: ProjectCommand) -> Result<(), CommandError> {
        let unrecorded = match self.open.as_mut().map(|o| &mut o.start) {
            None => None,
            Some(Start::Whole(pre)) => (**pre != self.project).then(|| (**pre).clone()),
            Some(Start::Parts(before)) => {
                before.prune(&self.project);
                // (only clips need care, as in `drop_step`)
                before.holds_clips().then(|| {
                    let mut pre = self.project.clone();
                    before.apply(&mut pre);
                    pre
                })
            }
        };
        let inverse = self.run(&c)?;
        if let Some(pre) = unrecorded {
            self.make_whole(pre);
        }
        if self.open.take().is_some() {
            self.begin_step();
        }
        self.typed += 1;
        let bytes = inverse.approx_bytes();
        self.push_step(Step {
            command: c,
            inverse,
            bytes,
        });
        self.revision += 1;
        self.push_event(Change::Committed(self.revision));
        Ok(())
    }

    pub fn undo(&mut self) -> bool {
        self.keep_whole();
        let Some(mut step) = self.undo.pop() else {
            return false;
        };
        match &step.inverse {
            Inverse::Track(c) => {
                if c.apply(&mut self.project).is_err() {
                    self.undo.push(step);
                    return false;
                }
            }
            Inverse::Insert(d) => delete::restore_insert(&mut self.project, d),
            Inverse::Clip(d) => delete::restore_clip(&mut self.project, d),
            Inverse::Parts(before, _) => {
                // as for a delta: redo brings back what undo took away, including what was written since
                let now = before.mirror(&self.project);
                before.apply(&mut self.project);
                step.inverse = Inverse::Parts(before.clone(), Box::new(now));
            }
            Inverse::Delta(back, _) => {
                // redo must bring back exactly what undo took away, including what was written after the step was recorded
                let now = self.project.clone();
                back.apply(&mut self.project);
                step.inverse = Inverse::Delta(
                    Box::new(Delta::between(&now, &self.project)),
                    Box::new(Delta::between(&self.project, &now)),
                );
            }
        }
        self.redo.push(step);
        self.revision += 1;
        self.push_event(Change::Undone(self.revision));
        true
    }

    pub fn redo(&mut self) -> bool {
        self.keep_whole();
        let Some(step) = self.redo.pop() else {
            return false;
        };
        match &step.inverse {
            Inverse::Delta(_, forward) => forward.apply(&mut self.project),
            Inverse::Parts(_, after) => after.apply(&mut self.project),
            _ => {
                if self.run(&step.command).is_err() {
                    return false;
                }
            }
        }
        self.undo.push(step);
        self.revision += 1;
        self.push_event(Change::Redone(self.revision));
        true
    }

    /// Applies `c` and returns its inverse.
    fn run(&mut self, c: &ProjectCommand) -> Result<Inverse, CommandError> {
        match c {
            // a batch of one clip delete (the Delete button and key) has that delete's exact inverse: a whole-project delta
            // would copy the project and keep every later clip as "changed"
            ProjectCommand::Batch(list)
                if matches!(list.as_slice(), [ProjectCommand::DeleteClip { .. }]) =>
            {
                self.run(&list[0])
            }
            ProjectCommand::Track(t) => Ok(Inverse::Track(t.apply(&mut self.project)?)),
            ProjectCommand::DeleteInsert { insert } => {
                let d = delete::delete_insert(&mut self.project, insert.get())
                    .map_err(CommandError::Refused)?;
                Ok(Inverse::Insert(d))
            }
            ProjectCommand::DeleteClip { clip } => {
                let d = delete::delete_clip(&mut self.project, clip.get())
                    .ok_or(CommandError::NoSuchClip(clip.get()))?;
                Ok(Inverse::Clip(d))
            }
            other => {
                if let Some(parts) = self.run_sparse(other)? {
                    return Ok(parts);
                }
                let pre = self.project.clone();
                match Self::run_child(&mut self.project, other) {
                    Ok(()) => Ok(Inverse::Delta(
                        Box::new(Delta::between(&self.project, &pre)),
                        Box::new(Delta::between(&pre, &self.project)),
                    )),
                    Err(e) => {
                        self.project = pre; // all or nothing
                        Err(e)
                    }
                }
            }
        }
    }

    /// [`ProjectManager::run`] holding only the clips `c` writes, never a copy of the project: what a typed command costs does not
    /// grow with the notes of the song. `None` (nothing changed) when `c` cannot be held this way.
    fn run_sparse(&mut self, c: &ProjectCommand) -> Result<Option<Inverse>, CommandError> {
        if self.whole_only {
            return Ok(None);
        }
        let mut before = Parts::new(&self.project);
        if !before.capture(&self.project, c) {
            return Ok(None);
        }
        #[cfg(debug_assertions)]
        let pre = self.project.clone();
        let done = Self::run_child(&mut self.project, c);
        #[cfg(debug_assertions)]
        {
            let mut back = self.project.clone();
            before.apply(&mut back);
            assert!(
                back == pre && back.beat_lab_resolved == pre.beat_lab_resolved,
                "the parts of a command do not give the project back: {c:?}"
            );
        }
        if let Err(e) = done {
            before.apply(&mut self.project); // all or nothing
            return Err(e);
        }
        before.prune(&self.project);
        let after = before.mirror(&self.project);
        Ok(Some(Inverse::Parts(Box::new(before), Box::new(after))))
    }

    /// Runs `c` on `p` without an exact inverse of its own (the caller holds the pre-image): any command, one level of a batch.
    fn run_child(p: &mut Project, c: &ProjectCommand) -> Result<(), CommandError> {
        match c {
            ProjectCommand::Track(t) => t.apply(p).map(|_| ()).map_err(CommandError::from),
            ProjectCommand::DeleteInsert { insert } => delete::delete_insert(p, insert.get())
                .map(|_| ())
                .map_err(CommandError::Refused),
            ProjectCommand::DeleteClip { clip } => delete::delete_clip(p, clip.get())
                .map(|_| ())
                .ok_or(CommandError::NoSuchClip(clip.get())),
            ProjectCommand::Batch(list) => list.iter().try_for_each(|c| Self::run_child(p, c)),
            other => Self::run_whole(p, other),
        }
    }

    fn run_whole(p: &mut Project, c: &ProjectCommand) -> Result<(), CommandError> {
        match c {
            ProjectCommand::SetInsertSettings { insert, settings } => {
                inserts::set_insert_settings(p, insert.get(), *settings)
                    .map_err(CommandError::Refused)
            }
            ProjectCommand::AssignClipInsert { clip, insert } => {
                if p.clips.iter().all(|x| x.id != clip.get()) {
                    return Err(CommandError::NoSuchClip(clip.get()));
                }
                inserts::assign_clip_insert(p, clip.get(), insert.get())
                    .map_err(CommandError::Refused)
            }
            ProjectCommand::ClearClipInsert { clip } => {
                if p.clips.iter().all(|x| x.id != clip.get()) {
                    return Err(CommandError::NoSuchClip(clip.get()));
                }
                inserts::assign_clip_insert(p, clip.get(), 0).map_err(CommandError::Refused)
            }
            ProjectCommand::AddSend { channel, to } => {
                let (ch, r) = (strip::resolve(p, *channel), to.get());
                let kind = p.track(r).map(|x| x.kind.clone());
                if let (ChannelRef::TrackStrip(t), false) = (ch, strip::exists(p, ch)) {
                    return Err(CommandError::NoSuchTrack(t));
                }
                match kind {
                    None => return Err(CommandError::NoSuchTrack(r)),
                    Some(TrackKind::Return) => {}
                    Some(_) => {
                        return Err(CommandError::Refused(
                            "A send can only go to a Return track.".into(),
                        ))
                    }
                }
                if routing::would_cycle(p, ch.node(), r) {
                    return Err(cycle(ch, ChannelRef::TrackStrip(r)));
                }
                let id = strip::all(p)
                    .flat_map(|x| x.sends.iter().map(|s| s.id))
                    .max()
                    .unwrap_or(0)
                    + 1;
                strip::edit(p, ch, |tr| {
                    yamaar_core::capacity::try_grow(&mut tr.sends, 1, "a send")?;
                    tr.sends.push(Send::new(id, r, 1.0, false));
                    Ok(())
                })
                .map_err(CommandError::Refused)
            }
            ProjectCommand::RemoveSend { channel, send } => {
                let ch = strip::resolve(p, *channel);
                if let (ChannelRef::TrackStrip(t), false) = (ch, strip::exists(p, ch)) {
                    return Err(CommandError::NoSuchTrack(t));
                }
                strip::edit(p, ch, |tr| {
                    let n = tr.sends.len();
                    tr.sends.retain(|s| s.id != *send);
                    if tr.sends.len() == n {
                        return Err(format!("No send {send}."));
                    }
                    Ok(())
                })
                .map_err(CommandError::Refused)
            }
            ProjectCommand::SetTrackOutput { track, to } => {
                let t = track.get();
                if p.track(t).is_none() {
                    return Err(CommandError::NoSuchTrack(t));
                }
                let target = to.map_or(-1, |x| x.get());
                if target >= 0 && routing::would_cycle(p, t, target) {
                    return Err(CommandError::Cycle {
                        from: t,
                        to: target,
                    });
                }
                if inserts::set_track_out_insert(p, t, target) {
                    Ok(())
                } else {
                    Err(CommandError::Refused(
                        "That output route is not allowed for this track.".into(),
                    ))
                }
            }
            ProjectCommand::LinkedCopy { clip } => patterns::linked_copy(p, clip.get())
                .map(|_| ())
                .map_err(CommandError::Refused),
            ProjectCommand::MakeUnique { clip } => patterns::make_unique(p, clip.get())
                .map(|_| ())
                .map_err(CommandError::Refused),
            ProjectCommand::AddTrack { index, track } => {
                if track.id <= 0 || p.track(track.id).is_some() {
                    return Err(CommandError::Refused(format!(
                        "track id {} is not new",
                        track.id
                    )));
                }
                if track.kind == TrackKind::Master
                    && p.tracks.iter().any(|t| t.kind == TrackKind::Master)
                {
                    return Err(CommandError::Refused(
                        "a project has one Master track".into(),
                    ));
                }
                if track.parent_id != -1 && p.track(track.parent_id).is_none() {
                    return Err(CommandError::NoSuchTrack(track.parent_id));
                }
                let at = (*index).min(p.tracks.len());
                yamaar_core::capacity::try_grow(&mut p.tracks, 1, "a track")
                    .map_err(CommandError::Refused)?;
                p.tracks.insert(at, (**track).clone());
                Ok(())
            }
            ProjectCommand::SetCreationMode { mode } => {
                yamaar_model::creation::set_creation_mode(p, *mode);
                Ok(())
            }
            ProjectCommand::SetTempo { bpm } => {
                if !bpm.is_finite() || !(20.0..=300.0).contains(bpm) {
                    return Err(CommandError::Refused(
                        "The tempo must be between 20 and 300 BPM.".into(),
                    ));
                }
                p.settings.bpm = (bpm * 100.0).round() / 100.0;
                Ok(())
            }
            ProjectCommand::SetTimeSignature {
                numerator,
                denominator,
            } => {
                if !(1..=16).contains(numerator) || ![2, 4, 8, 16].contains(denominator) {
                    return Err(CommandError::Refused(
                        "Time signature must be 1 - 16 beats over 2, 4, 8 or 16.".into(),
                    ));
                }
                p.settings.sig_num = *numerator;
                p.settings.sig_den = *denominator;
                Ok(())
            }
            ProjectCommand::SetMetronome { on } => {
                p.settings.metronome_on = *on;
                Ok(())
            }
            ProjectCommand::SetCountIn { bars } => {
                if !(0..=2).contains(bars) {
                    return Err(CommandError::Refused(
                        "The count-in is 0, 1 or 2 bars.".into(),
                    ));
                }
                p.settings.count_in_bars = *bars;
                Ok(())
            }
            ProjectCommand::SetMidiReplace { on } => {
                p.settings.midi_replace = *on;
                Ok(())
            }
            ProjectCommand::SetTrackMidiRouting {
                track,
                channel,
                input,
                input_channel,
                output,
                monitor,
            } => {
                let id = track.get();
                let t = p.track_mut(id).ok_or(CommandError::NoSuchTrack(id))?;
                if t.kind != yamaar_model::TrackKind::Midi {
                    return Err(CommandError::Refused(
                        "Only a MIDI track has MIDI routing.".into(),
                    ));
                }
                t.midi_channel = *channel;
                t.midi_input = input.clone();
                t.midi_input_channel = *input_channel;
                t.midi_output = output.clone();
                t.monitor_input = *monitor;
                Ok(())
            }
            ProjectCommand::SetTrackAudioInput {
                track,
                channel,
                stereo,
                monitor,
            } => {
                let id = track.get();
                let t = p.track_mut(id).ok_or(CommandError::NoSuchTrack(id))?;
                if t.kind != yamaar_model::TrackKind::Audio {
                    return Err(CommandError::Refused(
                        "Only an audio track has an audio input.".into(),
                    ));
                }
                t.input_channel = *channel;
                t.input_stereo = *stereo;
                t.monitor_input = *monitor;
                Ok(())
            }
            ProjectCommand::RenameTrack { track, name } => {
                let id = track.get();
                let t = p.track_mut(id).ok_or(CommandError::NoSuchTrack(id))?;
                if t.kind == yamaar_model::TrackKind::Master {
                    return Err(CommandError::Refused(
                        "The Master cannot be renamed.".into(),
                    ));
                }
                if name.trim().is_empty() {
                    return Err(CommandError::Refused("A track needs a name.".into()));
                }
                t.name = name.clone();
                Ok(())
            }
            ProjectCommand::SetTrackColour { track, colour } => {
                let id = track.get();
                let t = p.track_mut(id).ok_or(CommandError::NoSuchTrack(id))?;
                if t.kind == yamaar_model::TrackKind::Master {
                    return Err(CommandError::Refused("The Master has no colour.".into()));
                }
                t.colour = *colour;
                Ok(())
            }
            ProjectCommand::SetTrackParent { track, parent } => {
                yamaar_model::routing::set_track_parent(p, track.get(), parent.map(|t| t.get()))
                    .map_err(CommandError::Refused)
            }
            ProjectCommand::SetGraphLayout { nodes } => {
                let v: Vec<(i64, f64, f64)> =
                    nodes.iter().map(|(t, x, y)| (t.get(), *x, *y)).collect();
                yamaar_model::routing::set_graph_positions(p, &v).map_err(CommandError::Refused)
            }
            ProjectCommand::AddHostedEffect { channel, effect } => {
                fx::add_hosted_effect(p, *channel, effect.clone())
                    .map(|_| ())
                    .map_err(CommandError::Refused)
            }
            ProjectCommand::AddEffect {
                channel,
                kind,
                params,
            } => fx::add_effect(p, *channel, kind.clone(), params.clone())
                .map(|_| ())
                .map_err(CommandError::Refused),
            ProjectCommand::RemoveEffect { channel, effect } => {
                fx::remove_effect(p, *channel, *effect).map_err(CommandError::Refused)
            }
            ProjectCommand::MoveEffect {
                channel,
                effect,
                to,
            } => fx::move_effect(p, *channel, *effect, *to).map_err(CommandError::Refused),
            ProjectCommand::SetEffect {
                channel,
                effect,
                enabled,
                bypassed,
                params,
            } => fx::set_effect(p, *channel, *effect, *enabled, *bypassed, params.clone())
                .map_err(CommandError::Refused),
            ProjectCommand::SetSidechain {
                channel,
                effect,
                source,
            } => {
                if let Some(s) = source {
                    let to = strip::resolve(p, *channel);
                    if routing::would_cycle(p, s.get(), to.node()) && ChannelRef::from(*s) != to {
                        return Err(cycle(ChannelRef::from(*s), to));
                    }
                }
                fx::set_sidechain(p, *channel, *effect, *source).map_err(CommandError::Refused)
            }
            ProjectCommand::AddAutomationPoint { target, point } => {
                fx::add_point(p, *target, *point).map_err(CommandError::Refused)
            }
            ProjectCommand::MoveAutomationPoint {
                target,
                index,
                beat,
                value,
            } => fx::move_point(p, *target, *index, *beat, *value).map_err(CommandError::Refused),
            ProjectCommand::DeleteAutomationPoint { target, index } => {
                fx::delete_point(p, *target, *index).map_err(CommandError::Refused)
            }
            ProjectCommand::SetAutomationPointCurve {
                target,
                index,
                curve,
            } => fx::set_point_curve(p, *target, *index, *curve).map_err(CommandError::Refused),
            ProjectCommand::SetAutomation { target, points } => {
                fx::set_automation(p, *target, points.clone()).map_err(CommandError::Refused)
            }
            ProjectCommand::ClearLaneMuteSolo => {
                if yamaar_model::lanes::clear_mute_solo(p) {
                    Ok(())
                } else {
                    Err(CommandError::Refused("No lane is muted or soloed.".into()))
                }
            }
            ProjectCommand::AddPattern => rack::add_pattern(p)
                .map(|_| ())
                .map_err(CommandError::Refused),
            ProjectCommand::DeletePattern { pattern } => {
                rack::delete_pattern(p, *pattern).map_err(CommandError::Refused)
            }
            ProjectCommand::AddMarker { beat, name } => markers::add(p, *beat, name)
                .map(|_| ())
                .map_err(CommandError::Refused),
            ProjectCommand::RenameMarker { id, name } => {
                markers::rename(p, *id, name).map_err(CommandError::Refused)
            }
            ProjectCommand::MoveMarker { id, beat } => {
                markers::move_to(p, *id, *beat).map_err(CommandError::Refused)
            }
            ProjectCommand::DeleteMarker { id } => {
                markers::delete(p, *id).map_err(CommandError::Refused)
            }
            ProjectCommand::AddAutomationClip {
                target,
                name,
                start,
                length,
                points,
                track,
                lane,
            } => autoclip::add(
                p,
                *target,
                name,
                (*start, *length),
                points.clone(),
                (track.map_or(0, TrackId::get), *lane),
            )
            .map(|_| ())
            .map_err(CommandError::Refused),
            ProjectCommand::SetAutomationClip { clip, points } => {
                autoclip::set_points(p, *clip, points.clone()).map_err(CommandError::Refused)
            }
            ProjectCommand::RetargetAutomationClip { clip, target, name } => {
                autoclip::set_target(p, *clip, *target, name).map_err(CommandError::Refused)
            }
            ProjectCommand::SetControl { target, value } => {
                autoclip::set_control(p, *target, *value).map_err(CommandError::Refused)
            }
            ProjectCommand::SetTempoChange { beat, bpm } => {
                tempo::set(p, *beat, *bpm).map_err(CommandError::Refused)
            }
            ProjectCommand::MoveTempoChange { from, to } => {
                tempo::move_to(p, *from, *to).map_err(CommandError::Refused)
            }
            ProjectCommand::DeleteTempoChange { beat } => {
                tempo::delete(p, *beat).map_err(CommandError::Refused)
            }
            ProjectCommand::ChooseTake {
                group,
                take,
                from,
                to,
            } => takes::choose(p, *group, *take, *from, *to).map_err(CommandError::Refused),
            ProjectCommand::RenameTake { group, take, name } => {
                takes::rename_take(p, *group, *take, name).map_err(CommandError::Refused)
            }
            ProjectCommand::DeleteTake { group, take } => {
                takes::delete_take(p, *group, *take).map_err(CommandError::Refused)
            }
            ProjectCommand::FlattenTakes { group } => {
                takes::flatten(p, *group).map_err(CommandError::Refused)
            }
            ProjectCommand::SetMidiKnob { target, knob } => match knob {
                Some(k) => midimap::learn(p, *target, *k),
                None => midimap::forget(p, *target),
            }
            .map_err(CommandError::Refused),
            ProjectCommand::SetPatternSwing { pattern, swing } => {
                rack::set_pattern_swing(p, *pattern, *swing).map_err(CommandError::Refused)
            }
            ProjectCommand::RenamePattern { pattern, name } => {
                rack::rename_pattern(p, *pattern, name).map_err(CommandError::Refused)
            }
            ProjectCommand::SetPatternSteps { pattern, steps } => {
                rack::set_pattern_steps(p, *pattern, *steps).map_err(CommandError::Refused)
            }
            ProjectCommand::SetStep {
                pattern,
                channel,
                step,
                state,
            } => {
                rack::set_step(p, *pattern, *channel, *step, *state).map_err(CommandError::Refused)
            }
            ProjectCommand::SetNotes {
                pattern,
                channel,
                notes,
            } => {
                rack::set_notes(p, *pattern, *channel, notes.clone()).map_err(CommandError::Refused)
            }
            ProjectCommand::AddChannel {
                name,
                source,
                colour,
                sample,
            } => rack::add_channel(p, name, source, *colour, sample.as_deref())
                .map(|_| ())
                .map_err(CommandError::Refused),
            ProjectCommand::AddSampleChannel {
                name,
                colour,
                asset,
            } => {
                let listed = match p.assets.iter().find(|a| a.id == asset.id) {
                    Some(a) if a.path != asset.path => {
                        return Err(CommandError::Refused(format!(
                            "asset id {} already names a different file",
                            asset.id
                        )))
                    }
                    Some(_) => true,
                    None => false,
                };
                if !listed {
                    p.assets.push(asset.clone());
                }
                rack::add_channel(p, name, "sample", *colour, Some(asset.id.as_str()))
                    .map(|_| ())
                    .map_err(|e| {
                        if !listed {
                            p.assets.retain(|a| a.id != asset.id);
                        }
                        CommandError::Refused(e)
                    })
            }
            ProjectCommand::AddPluginChannel { plugin, colour } => {
                yamaar_model::rack_instruments::add_plugin_channel(p, plugin, *colour)
                    .map(|_| ())
                    .map_err(CommandError::Refused)
            }
            ProjectCommand::DeleteChannel { channel } => {
                rack::delete_channel(p, *channel).map_err(CommandError::Refused)
            }
            ProjectCommand::SetChannel { channel, params } => {
                rack::set_channel(p, *channel, *params).map_err(CommandError::Refused)
            }
            ProjectCommand::SetSampleParams { channel, params } => {
                rack::set_sample_params(p, *channel, *params).map_err(CommandError::Refused)
            }
            ProjectCommand::SetChannelOutput { channel, output } => {
                rack::set_channel_output(p, *channel, *output).map_err(CommandError::Refused)
            }
            ProjectCommand::SetRack { rack } => {
                let before = Rack::read(&p.raw)
                    .map(|r| r.problems(p))
                    .unwrap_or_default();
                if let Some(m) = rack.problems(p).into_iter().find(|m| !before.contains(m)) {
                    return Err(CommandError::Refused(m));
                }
                rack.write(&mut p.raw);
                Ok(())
            }
            ProjectCommand::AssignClips { clips, track, by } => {
                unassigned::assign(p, clips, track.get(), *by).map_err(CommandError::Refused)
            }
            ProjectCommand::AssignClipsToNewTrack { clips, name } => {
                unassigned::assign_to_new(p, clips, name.as_deref())
                    .map(|_| ())
                    .map_err(CommandError::Refused)
            }
            ProjectCommand::DeleteTrackAndClips { track } => {
                delete::delete_track_and_clips(p, track.get())
                    .map(|_| ())
                    .map_err(CommandError::Refused)
            }
            ProjectCommand::DeleteTrack { track } => {
                delete::delete_track(p, track.get()).map_err(CommandError::Refused)
            }
            ProjectCommand::AddClips { clips } => {
                let mut seen: std::collections::HashSet<i64> =
                    p.clips.iter().map(|x| x.id).collect();
                for c in clips {
                    if !seen.insert(c.id) {
                        return Err(CommandError::Refused(format!(
                            "clip id {} is not new",
                            c.id
                        )));
                    }
                    Self::check_clip_geometry(p, c)?;
                }
                p.clips.extend(clips.iter().cloned());
                Ok(())
            }
            ProjectCommand::RemoveClips { clips } => {
                let have: std::collections::HashSet<i64> = p.clips.iter().map(|x| x.id).collect();
                for id in clips {
                    if !have.contains(id) {
                        return Err(CommandError::NoSuchClip(*id));
                    }
                }
                let gone: std::collections::HashSet<i64> = clips.iter().copied().collect();
                p.clips.retain(|c| !gone.contains(&c.id));
                Ok(())
            }
            ProjectCommand::SetClipMidi {
                clip,
                notes,
                controls,
                programs,
            } => {
                let Some(c) = p.clips.iter_mut().find(|x| x.id == *clip) else {
                    return Err(CommandError::NoSuchClip(*clip));
                };
                if c.kind != yamaar_model::ClipKind::Midi {
                    return Err(CommandError::Refused(format!(
                        "clip {clip} is not a MIDI clip"
                    )));
                }
                for n in notes.iter().filter(|n| !c.notes.contains(n)) {
                    if !(0..=127).contains(&n.pitch)
                        || !(n.velocity.is_finite() && (0.0..=127.0).contains(&n.velocity))
                        || !(n.start.is_finite() && n.start >= 0.0)
                        || !(n.length.is_finite() && n.length > 0.0)
                    {
                        return Err(CommandError::Refused(format!(
                            "note {} of clip {clip} is outside pitch 0..127, velocity 0..127, start >= 0, length > 0",
                            n.id
                        )));
                    }
                }
                c.notes = notes.clone();
                c.controls = controls.clone();
                c.programs = programs.clone();
                Ok(())
            }
            ProjectCommand::SetTracks { tracks } => {
                for t in tracks {
                    let Some(old) = p.track(t.id) else {
                        return Err(CommandError::NoSuchTrack(t.id));
                    };
                    if old.kind != t.kind {
                        return Err(CommandError::Refused(format!(
                            "track {} cannot change its kind",
                            t.id
                        )));
                    }
                }
                for t in tracks {
                    if let Some(slot) = p.tracks.iter_mut().find(|x| x.id == t.id) {
                        *slot = t.clone();
                    }
                }
                Ok(())
            }
            ProjectCommand::RemoveTracks { tracks } => {
                for id in tracks {
                    match p.track(*id) {
                        None => return Err(CommandError::NoSuchTrack(*id)),
                        Some(t) if t.kind == TrackKind::Master => {
                            return Err(CommandError::Refused(
                                "the Master cannot be removed".into(),
                            ))
                        }
                        Some(_) => {}
                    }
                }
                p.tracks.retain(|t| !tracks.contains(&t.id));
                Ok(())
            }
            ProjectCommand::SetTrackOrder { order } => {
                let mut have: Vec<i64> = p
                    .tracks
                    .iter()
                    .filter(|t| t.kind != TrackKind::Master)
                    .map(|t| t.id)
                    .collect();
                let mut want = order.clone();
                have.sort_unstable();
                want.sort_unstable();
                if have != want {
                    return Err(CommandError::Refused(
                        "a track order must list every track (not the Master) once".into(),
                    ));
                }
                let mut old = std::mem::take(&mut p.tracks);
                let master_at = old.iter().position(|t| t.kind == TrackKind::Master);
                let master_last = master_at.is_none_or(|i| i + 1 == old.len());
                let master = master_at.map(|i| (i, old.remove(i)));
                for id in order {
                    if let Some(i) = old.iter().position(|t| t.id == *id) {
                        p.tracks.push(old.remove(i));
                    }
                }
                if let Some((at, m)) = master {
                    let at = if master_last {
                        p.tracks.len()
                    } else {
                        at.min(p.tracks.len())
                    };
                    p.tracks.insert(at, m);
                }
                Ok(())
            }
            ProjectCommand::SetAssets { assets } => {
                let mut seen = std::collections::HashSet::new();
                if !assets.iter().all(|a| seen.insert(a.id.as_str())) {
                    return Err(CommandError::Refused("an asset id is listed twice".into()));
                }
                p.assets = assets.clone();
                Ok(())
            }
            ProjectCommand::SetSettings { settings } => {
                p.settings = (**settings).clone();
                Ok(())
            }
            ProjectCommand::SetBeatLabData {
                lanes,
                inserts,
                insert_channels,
            } => {
                p.beat_lab_lanes = lanes.clone();
                p.inserts = inserts.clone();
                p.insert_channels = insert_channels.clone();
                Ok(())
            }
            ProjectCommand::SetRawKeys { set, remove } => {
                for k in remove {
                    p.raw.remove(k);
                }
                for (k, v) in set {
                    p.raw.set(k, v.clone());
                }
                Ok(())
            }
            ProjectCommand::SetClipOrder { order } => {
                let mut have: Vec<i64> = p.clips.iter().map(|c| c.id).collect();
                let mut want = order.clone();
                have.sort_unstable();
                want.sort_unstable();
                if have != want {
                    return Err(CommandError::Refused(
                        "a clip order must list every clip once".into(),
                    ));
                }
                reorder_clips(&mut p.clips, order);
                Ok(())
            }
            ProjectCommand::SetProjectInfo {
                version,
                id,
                name,
                notes,
                modified,
                has_arrangement,
                warnings,
            } => {
                p.version = *version;
                p.id = id.clone();
                p.name = name.clone();
                p.notes = notes.clone();
                p.modified = modified.clone();
                p.has_arrangement = *has_arrangement;
                p.warnings = warnings.clone();
                Ok(())
            }
            ProjectCommand::SetClips { clips } => {
                let places = clip_places(&p.clips);
                for c in clips {
                    let Some(old) = places.get(&c.id).map(|i| &p.clips[*i]) else {
                        return Err(CommandError::NoSuchClip(c.id));
                    };
                    if old.kind != c.kind {
                        return Err(CommandError::Refused(format!(
                            "clip {} cannot change its kind",
                            c.id
                        )));
                    }
                    if !(c.start.is_finite()
                        && c.start >= 0.0
                        && c.length.is_finite()
                        && c.length > 0.0)
                    {
                        return Err(CommandError::Refused(format!(
                            "clip {} needs a start of 0 or more and a length above 0",
                            c.id
                        )));
                    }
                    if c.track_id != -1 && p.track(c.track_id).is_none() {
                        return Err(CommandError::NoSuchTrack(c.track_id));
                    }
                }
                for c in clips {
                    if let Some(i) = places.get(&c.id) {
                        p.clips[*i] = c.clone();
                    }
                }
                Ok(())
            }
            // handled with exact inverses in `run`; `Edit` is only a history marker made by `ProjectManager::edit`
            ProjectCommand::Edit
            | ProjectCommand::Batch(_)
            | ProjectCommand::Track(_)
            | ProjectCommand::DeleteInsert { .. }
            | ProjectCommand::DeleteClip { .. } => Err(CommandError::Refused(
                "internal: command routed to the wrong handler".into(),
            )),
        }
    }
}
