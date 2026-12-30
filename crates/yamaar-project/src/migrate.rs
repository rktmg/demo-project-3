//! Project format v22 and the migration of v1-v21 files to it (ADR-0006, ADR-0008, P2).
//!
//! * Files of version 1-21 are always readable and are NEVER rewritten silently: a loaded legacy project keeps its version until the
//!   user confirms the upgrade (`needs_upgrade_confirmation`). New projects are v22 from the start (O-5).
//! * [`migrate`] is pure: it validates, resolves the routing (ADR-0003) and returns the v22 project with a [`MigrationReport`]; it
//!   refuses (changing nothing) when the project has a routing cycle or duplicate track ids.
//! * [`save_upgraded`] is the one place that writes a legacy file as v22: it first keeps the original bytes in a `.v<N>.bak` beside
//!   the file (never overwriting an older backup), migrates, writes, reads the file back and compares an [`Inventory`] of the
//!   original with the written file. Any difference stops the save with an error; nothing is lost silently.
//!
//! What v21 added (v22 keeps all of it and adds the typed Channel Rack, ADR-0008): the same arrangement, mixer, effect, plug-in-state, automation and legacy lane data as v20 (all kept verbatim in
//! the model and its `raw` keys), plus the semantics of ADR-0002..0004: lane Mute / Solo are project state that applies in every
//! workspace, a clip may have no track (Unassigned, track id -1) and plays to the Master, and a clip's routing is the canonical
//! `Assignment` of `yamaar_model::routing`.

use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};
use yamaar_core::{YamAarError, YamAarResult};
use yamaar_model::routing::{resolve_assignments, validate_routing, RoutingReport};
use yamaar_model::Project;

/// The format version this build writes.
pub const TARGET_VERSION: i64 = 22;

/// What a project holds, counted so that a migration can prove nothing was lost.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Inventory {
    pub tracks: usize,
    pub clips: usize,
    pub assets: usize,
    pub effects: usize,
    pub sends: usize,
    pub notes: usize,
    pub inserts: usize,
    pub insert_channels: usize,
    pub lanes: usize,
    /// Channel Rack (v22): channels, patterns, step rows and note sets.
    pub rack_channels: usize,
    pub rack_patterns: usize,
    pub rack_steps: usize,
    pub rack_notes: usize,
    pub root_keys: BTreeSet<String>,
}

impl Inventory {
    pub fn of(p: &Project) -> Inventory {
        let strips = || p.tracks.iter().chain(p.insert_channels.iter());
        let rack = yamaar_model::rack::Rack::read(&p.raw);
        Inventory {
            tracks: p.tracks.len(),
            clips: p.clips.len(),
            assets: p.assets.len(),
            effects: strips().map(|t| t.effects.len()).sum(),
            sends: strips().map(|t| t.sends.len()).sum(),
            notes: p.clips.iter().map(|c| c.notes.len()).sum(),
            inserts: p.inserts.len(),
            insert_channels: p.insert_channels.len(),
            lanes: p.beat_lab_lanes.len(),
            rack_channels: rack.as_ref().map_or(0, |r| r.channels.len()),
            rack_patterns: rack.as_ref().map_or(0, |r| r.patterns.len()),
            rack_steps: rack.as_ref().map_or(0, |r| {
                r.patterns
                    .iter()
                    .flat_map(|x| &x.rows)
                    .map(|x| x.steps.len())
                    .sum()
            }),
            rack_notes: rack.as_ref().map_or(0, |r| {
                r.patterns
                    .iter()
                    .flat_map(|x| &x.note_sets)
                    .map(|x| x.notes.len())
                    .sum()
            }),
            root_keys: p
                .to_value()
                .as_obj()
                .map(|o| o.iter().map(|(k, _)| k.to_string()).collect())
                .unwrap_or_default(),
        }
    }

    /// What `later` has less of than `self` (empty = nothing was lost).
    pub fn lost_in(&self, later: &Inventory) -> Vec<String> {
        let mut out = Vec::new();
        let mut cmp = |name: &str, a: usize, b: usize| {
            if b < a {
                out.push(format!("{name}: {a} before, {b} after"));
            }
        };
        cmp("tracks", self.tracks, later.tracks);
        cmp("clips", self.clips, later.clips);
        cmp("assets", self.assets, later.assets);
        cmp("effects", self.effects, later.effects);
        cmp("sends", self.sends, later.sends);
        cmp("notes", self.notes, later.notes);
        cmp("inserts", self.inserts, later.inserts);
        cmp(
            "insert channels",
            self.insert_channels,
            later.insert_channels,
        );
        cmp("lanes", self.lanes, later.lanes);
        cmp("rack channels", self.rack_channels, later.rack_channels);
        cmp("rack patterns", self.rack_patterns, later.rack_patterns);
        cmp("rack steps", self.rack_steps, later.rack_steps);
        cmp("rack notes", self.rack_notes, later.rack_notes);
        for k in self.root_keys.difference(&later.root_keys) {
            out.push(format!("root key {k:?} is missing after"));
        }
        out
    }
}

/// What a migration found and decided. Shown to the user before the first v22 save of a legacy project.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct MigrationReport {
    pub from_version: i64,
    pub to_version: i64,
    /// ADR-0003: how every clip's routing was resolved (own track, shared Insert, stand-alone Insert, implied channels, Unassigned).
    pub routing: RoutingReport,
    /// Routing problems found (dangling routes). Cycles and duplicate ids are errors, not entries here.
    pub routing_issues: Vec<String>,
    /// v22: Channel Rack references that do not resolve (steps or notes for a missing channel, a clip playing a missing pattern,
    /// a channel playing into a missing track, ...). They are KEPT as they are and reported; duplicate ids stop the migration.
    pub rack_issues: Vec<String>,
    /// Lane headers with a Mute or Solo: since ADR-0002 they apply everywhere, so the project may sound different in
    /// Studio Mode than it did when the file was written. Always reported.
    pub lanes_now_always_applied: usize,
    /// True when the project was already v22 or newer (nothing to migrate).
    pub already_current: bool,
}

impl MigrationReport {
    /// True when the upgrade changes nothing a listener could notice and nothing needed repair.
    pub fn is_clean(&self) -> bool {
        self.routing.is_clean()
            && self.routing_issues.is_empty()
            && self.rack_issues.is_empty()
            && self.lanes_now_always_applied == 0
    }
}

/// True when saving this project as v22 needs the user's confirmation (a legacy file; ADR-0006).
pub fn needs_upgrade_confirmation(p: &Project) -> bool {
    p.version < TARGET_VERSION
}

/// The report a migration of `p` would give, without migrating (read-only).
pub fn plan(p: &Project) -> MigrationReport {
    let (_, routing) = resolve_assignments(p);
    MigrationReport {
        from_version: p.version,
        to_version: p.version.max(TARGET_VERSION),
        routing,
        routing_issues: validate_routing(p)
            .into_iter()
            .filter(|i| !i.contains("cycle"))
            .collect(),
        rack_issues: yamaar_model::rack::Rack::read(&p.raw)
            .map(|r| r.problems(p))
            .unwrap_or_default(),
        lanes_now_always_applied: p.beat_lab_lanes.iter().filter(|l| l.mute || l.solo).count(),
        already_current: p.version >= TARGET_VERSION,
    }
}

/// Migrates `p` to v22 in memory. `Err` (and `p` untouched) for a project that cannot be migrated safely.
pub fn migrate(p: &Project) -> YamAarResult<(Project, MigrationReport)> {
    if p.is_newer_than_known() {
        return Err(YamAarError::Unsupported(format!(
            "the project is version {}, newer than this build understands ({TARGET_VERSION}); it is opened read-only",
            p.version
        )));
    }
    if let Some(c) = validate_routing(p).iter().find(|i| i.contains("cycle")) {
        return Err(YamAarError::Invalid(format!(
            "the project cannot be migrated: {c}. Nothing was changed."
        )));
    }
    let mut ids = BTreeSet::new();
    if let Some(t) = p.tracks.iter().find(|t| !ids.insert(t.id)) {
        return Err(YamAarError::Invalid(format!(
            "the project cannot be migrated: duplicate track id {}. Nothing was changed.",
            t.id
        )));
    }
    if let Some(r) = yamaar_model::rack::Rack::read(&p.raw) {
        // v22 needs unique, valid ids: a reference to a duplicated id would be ambiguous, so nothing is guessed or renumbered
        if let Some(m) = r
            .problems(p)
            .into_iter()
            .find(|m| m.contains("used twice") || m.contains("no valid id"))
        {
            return Err(YamAarError::Invalid(format!(
                "the project cannot be migrated: {m}. Nothing was changed."
            )));
        }
    }
    let report = plan(p);
    let mut out = p.clone();
    out.version = out.version.max(TARGET_VERSION);
    let lost = Inventory::of(p).lost_in(&Inventory::of(&out));
    if !lost.is_empty() {
        return Err(YamAarError::Invalid(format!(
            "migration would lose data ({}); stopped",
            lost.join("; ")
        )));
    }
    Ok((out, report))
}

fn with_suffix(p: &Path, suffix: &str) -> PathBuf {
    let mut s = p.as_os_str().to_os_string();
    s.push(suffix);
    PathBuf::from(s)
}

/// `<path>.v<from>.bak`, or `.v<from>.bak.1`, `.2`, ... when an earlier backup exists: a backup is never overwritten.
fn free_backup_path(path: &Path, from: i64) -> PathBuf {
    let base = with_suffix(path, &format!(".v{from}.bak"));
    if !base.exists() {
        return base;
    }
    (1..)
        .map(|n| with_suffix(&base, &format!(".{n}")))
        .find(|p| !p.exists())
        .expect("an unused backup name")
}

/// The result of a confirmed upgrade save.
#[derive(Debug)]
pub struct Upgraded {
    pub report: MigrationReport,
    /// The copy of the original file, when there was one.
    pub backup: Option<PathBuf>,
}

/// Saves `p` as v22 to `path` after the user confirmed the upgrade. Order: keep the original bytes in a `.v<N>.bak` (verified), migrate and
/// validate, write the file atomically, read it back and compare. On any failure the original file is still there, and so is the backup.
pub fn save_upgraded(path: &Path, p: &Project) -> YamAarResult<Upgraded> {
    let original = fs::read(path).ok();
    let backup = match &original {
        Some(bytes) => {
            let from = crate::read_project_bytes(bytes)
                .map(|o| o.version)
                .unwrap_or(p.version);
            let target = free_backup_path(path, from);
            crate::store::write_atomic(&target, bytes)?;
            if fs::read(&target)? != *bytes {
                return Err(YamAarError::Io(format!(
                    "the backup {} does not match the original; the file was not changed",
                    target.display()
                )));
            }
            Some(target)
        }
        None => None,
    };
    let (migrated, report) = migrate(p)?;
    let text = {
        let mut s = crate::json::write(&migrated.to_value(), 1);
        s.push('\n');
        s
    };
    // validate what will be written before it replaces anything
    let back = crate::read_project_str(&text)?;
    if back.version != TARGET_VERSION.max(p.version) {
        return Err(YamAarError::Invalid(format!(
            "the migrated file reads back as version {}; stopped",
            back.version
        )));
    }
    let lost = Inventory::of(p).lost_in(&Inventory::of(&back));
    if !lost.is_empty() {
        return Err(YamAarError::Invalid(format!(
            "the migrated file would lose data ({}); the original was kept",
            lost.join("; ")
        )));
    }
    crate::store::write_atomic(path, text.as_bytes())?;
    if fs::read(path)? != text.as_bytes() {
        return Err(YamAarError::Io(
            "the saved file differs from what was written; the backup holds the original".into(),
        ));
    }
    Ok(Upgraded { report, backup })
}

#[cfg(test)]
mod tests {
    use super::*;
    use yamaar_model::{Clip, Track, TrackKind};

    fn project() -> Project {
        let mut p = Project::new("m", "M");
        p.version = 17;
        p.tracks.push(Track::new(1, "A", TrackKind::Audio));
        p.clips.push(Clip::new_audio(10, 1, "a", 0.0, 4.0));
        p
    }

    #[test]
    fn a_legacy_project_needs_confirmation_and_a_current_one_does_not() {
        let mut p = project();
        assert!(needs_upgrade_confirmation(&p));
        p.version = TARGET_VERSION;
        assert!(!needs_upgrade_confirmation(&p));
    }

    #[test]
    fn migration_is_pure_idempotent_and_reports() {
        let p = project();
        let (m, r) = migrate(&p).unwrap();
        assert_eq!(m.version, TARGET_VERSION);
        assert_eq!(p.version, 17, "the input is untouched");
        assert_eq!(r.from_version, 17);
        assert!(r.is_clean());
        let (m2, r2) = migrate(&m).unwrap();
        assert_eq!(m2, m, "migrating twice changes nothing more");
        assert!(r2.already_current);
    }

    #[test]
    fn a_newer_file_is_refused_and_a_cycle_is_refused() {
        let mut p = project();
        // genuinely beyond what this build understands (ADR-0016 made 23, TARGET_VERSION + 1, a known version: a
        // Rack Channel sample source; MAX_KNOWN_VERSION + 1 is the first version this build does not know)
        p.version = yamaar_model::project::MAX_KNOWN_VERSION + 1;
        assert!(migrate(&p).is_err());
        let mut q = project();
        q.tracks.push(Track::new(2, "R", TrackKind::Return));
        q.tracks.push(Track::new(3, "R2", TrackKind::Return));
        q.tracks[1]
            .sends
            .push(yamaar_model::Send::new(1, 3, 0.5, false));
        q.tracks[2]
            .sends
            .push(yamaar_model::Send::new(2, 2, 0.5, false));
        let e = migrate(&q).unwrap_err();
        assert!(format!("{e:?}").contains("cycle"));
    }

    /// ADR-0016: migrating a v22 (or older) project that has no sample channel still lands on `TARGET_VERSION` (22),
    /// not 23 — version 23 is written only once a sample channel actually exists (`rack::add_channel`), never by an
    /// ordinary migration or save.
    #[test]
    fn migrating_a_project_without_a_sample_channel_stays_at_target_version() {
        let (m, _) = migrate(&project()).unwrap();
        assert_eq!(m.version, TARGET_VERSION);

        // a project already at 23 (it has, or once had, a sample channel) is read fully, not treated as "newer than
        // known" (this build understands 23) and migration never lowers it back to 22
        let mut with_sample = project();
        with_sample.version = yamaar_model::project::SAMPLE_CHANNEL_VERSION;
        assert!(!with_sample.is_newer_than_known());
        let (m2, r2) = migrate(&with_sample).unwrap();
        assert_eq!(m2.version, yamaar_model::project::SAMPLE_CHANNEL_VERSION);
        assert!(r2.already_current);
    }

    #[test]
    fn inventory_names_what_was_lost() {
        let p = project();
        let mut q = p.clone();
        q.clips.clear();
        let lost = Inventory::of(&p).lost_in(&Inventory::of(&q));
        assert_eq!(lost, ["clips: 1 before, 0 after"]);
        assert!(Inventory::of(&p).lost_in(&Inventory::of(&p)).is_empty());
    }
}
