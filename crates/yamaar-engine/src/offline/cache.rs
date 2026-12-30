//! Project fingerprints, the prepared-buffer cache and the mixer gain / send / effect parameter helpers.

use super::*;

/// Hash of the project with the values that can change without changing what the engine is made of: fader, pan, mute, solo,
/// send level and effect parameters. Two renderers with the same fingerprint have the same strips, clips, notes, effects
/// and routes, so the newer may take over the older one's running state (see [`Renderer::adopt_from`]).
pub fn structure_fingerprint(p: &Project) -> u64 {
    fingerprint_without_values(p, true)
}

/// Like [`structure_fingerprint`] but mute and solo are kept: they decide more than gains (a muted track's Channel Rack
/// hits are not generated, see `rack.rs`), so a change of them is rebuilt (and adopted), not sent through the parameter
/// lane. Two projects with the same lane fingerprint differ only in fader, pan, send level and effect parameters.
pub fn lane_fingerprint(p: &Project) -> u64 {
    fingerprint_without_values(p, false)
}

pub(super) fn fingerprint_without_values(p: &Project, clear_switches: bool) -> u64 {
    // where an automation clip drives a control, the value of that control is part of the curve the renderer was built with
    let automated = yamaar_model::autoclip::resolve(p);
    let p = automated.as_ref().unwrap_or(p);
    use std::fmt::Write;
    use std::hash::Hasher;
    /// Feeds formatted text straight into the hasher, so no string of the whole project is built.
    struct Feed(std::collections::hash_map::DefaultHasher);
    impl Write for Feed {
        fn write_str(&mut self, s: &str) -> std::fmt::Result {
            self.0.write(s.as_bytes());
            Ok(())
        }
    }
    // every field is named here: a new one does not compile until it is hashed. The clips (the bulk of a large project) are
    // read in place; only the tracks, whose values are cleared, are copied, one at a time.
    let Project {
        version,
        id,
        name,
        notes,
        modified,
        settings,
        assets,
        tracks,
        clips,
        beat_lab_lanes,
        inserts,
        insert_channels,
        lanes_bypassed,
        beat_lab_resolved,
        has_arrangement,
        warnings,
        raw,
    } = p;
    let mut h = Feed(Default::default());
    let _ = write!(
        h,
        "{:?}",
        (version, id, name, notes, modified, settings, assets, clips)
    );
    let _ = write!(
        h,
        "{:?}",
        (
            beat_lab_lanes,
            inserts,
            insert_channels,
            lanes_bypassed,
            beat_lab_resolved,
            has_arrangement,
            warnings,
            raw
        )
    );
    for t in tracks {
        let mut t = t.clone();
        t.volume = 0.0;
        t.pan = 0.0;
        if clear_switches {
            t.mute = false;
            t.solo = false;
        }
        for s in &mut t.sends {
            s.level = 0.0;
        }
        for e in &mut t.effects {
            e.params.clear();
        }
        let _ = write!(h, "{t:?}");
    }
    h.0.finish()
}

/// Edited / sample-rate-converted clip audio kept between renderer builds, oldest dropped first once the total passes the budget.
pub(super) static PREPARED: std::sync::Mutex<Vec<(u64, std::sync::Arc<AudioBuffer>)>> =
    std::sync::Mutex::new(Vec::new());
pub(super) const PREPARED_BUDGET_BYTES: usize = 256 * 1024 * 1024;

/// The gains of every track of `project` (project order), and the same with volume 1 and pan 0 (the mute / solo factor).
pub(crate) fn mixer_gains(project: &Project) -> (Vec<MixerGains>, Vec<MixerGains>) {
    let mixer: Vec<MixerTrack> = project
        .tracks
        .iter()
        .map(|t| MixerTrack {
            id: t.id,
            parent_id: t.parent_id,
            is_folder: t.kind == TrackKind::Folder,
            is_master: t.kind == TrackKind::Master,
            is_return: t.kind == TrackKind::Return,
            mute: t.mute,
            solo: t.solo,
            volume: t.volume as f32,
            pan: t.pan as f32,
        })
        .collect();
    let gains = compute_mixer_gains(&mixer);
    let neutral: Vec<MixerTrack> = mixer
        .iter()
        .map(|m| MixerTrack {
            volume: 1.0,
            pan: 0.0,
            ..m.clone()
        })
        .collect();
    (gains, compute_mixer_gains(&neutral))
}

/// 1 when send `s` of a strip with gains `g` is heard (on, not muted, strip audible), else 0.
pub(crate) fn send_factor(s: &yamaar_model::Send, g: &MixerGains) -> f32 {
    if s.enabled && !s.muted {
        g.send
    } else {
        0.0
    }
}

/// The normalised parameters a built-in effect runs with: its defaults, overwritten by the stored values (extra stored
/// values are ignored). `None` for effects without a built-in parameter table (plug-ins, synths).
pub(crate) fn effect_params(e: &yamaar_model::Effect) -> Option<Vec<f32>> {
    let mut params = default_params(e.kind.tag())?;
    for (i, v) in e.params.iter().enumerate().take(params.len()) {
        params[i] = *v as f32;
    }
    Some(params)
}

/// Identifies the result of editing / converting `buf`: the source (its address, size and a sample of its content), the
/// edit, the tempo and the target rate.
pub(super) fn prepared_key(
    asset: &str,
    buf: &AudioBuffer,
    edit: &Option<ClipEdit>,
    bpm: f64,
    rate: u32,
) -> u64 {
    use std::hash::{Hash, Hasher};
    let mut h = std::collections::hash_map::DefaultHasher::new();
    asset.hash(&mut h);
    buf.sample_rate.hash(&mut h);
    buf.channels.len().hash(&mut h);
    for ch in &buf.channels {
        (ch.as_ptr() as usize).hash(&mut h);
        ch.len().hash(&mut h);
        let step = (ch.len() / 251).max(1);
        for v in ch.iter().step_by(step) {
            v.to_bits().hash(&mut h);
        }
    }
    format!("{edit:?}").hash(&mut h);
    bpm.to_bits().hash(&mut h);
    rate.hash(&mut h);
    h.finish()
}

/// The part of the key of a clip that follows the tempo in a song whose tempo changes: the tempos and where the clip stands.
pub(super) fn timing_key(clock: &Clock, zero: f64) -> u64 {
    use std::hash::{Hash, Hasher};
    let mut h = std::collections::hash_map::DefaultHasher::new();
    format!("{clock:?}").hash(&mut h);
    zero.to_bits().hash(&mut h);
    h.finish()
}

/// How many edited / converted clip copies are kept between builds (for tests and diagnostics).
pub fn prepared_cache_entries() -> usize {
    PREPARED.lock().map_or(0, |v| v.len())
}

pub(super) fn prepared_get(key: u64) -> Option<std::sync::Arc<AudioBuffer>> {
    let v = PREPARED.lock().ok()?;
    v.iter().find(|(k, _)| *k == key).map(|(_, b)| b.clone())
}

pub(super) fn prepared_put(key: u64, b: std::sync::Arc<AudioBuffer>) {
    let Ok(mut v) = PREPARED.lock() else { return };
    v.retain(|(k, _)| *k != key);
    v.push((key, b));
    let bytes = |b: &AudioBuffer| b.channels.iter().map(|c| c.len() * 4).sum::<usize>();
    while v.len() > 1 && v.iter().map(|(_, b)| bytes(b)).sum::<usize>() > PREPARED_BUDGET_BYTES {
        v.remove(0);
    }
}
