//! Channel Rack playback: the steps and notes of the patterns placed on the arrangement (pattern clips) become timed hits of the
//! built-in drum voices (`yamaar_dsp::drums`) and of sample channels. A channel with an instrument is a strip of its own
//! (`yamaar_model::rack_instruments`). A pattern clip plays its pattern from the clip start (plus an optional
//! `patternOffset` in beats stored on the clip), repeating until the clip ends; step k is at k × 1/4 beat.

use yamaar_core::Obj;
use yamaar_model::{Clip, ClipKind, Project, Track, TrackKind};

pub use yamaar_model::rack::STEP_BEATS;

/// One drum hit ready to mix: absolute frame, voice index (`Drum::index`) and left / right gain.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Hit {
    pub frame: i64,
    pub drum: usize,
    pub gl: f32,
    pub gr: f32,
}

/// One Rack Channel sample hit (ADR-0016), ready to mix once `asset` is resolved to decoded audio: absolute frame, the
/// project asset id it plays, the portion of the sample to play (frames, native to the asset's own sample rate; 0
/// length means "the whole sample"), and left / right gain. Resolving `asset` to actual audio, and any sample-rate
/// conversion to the engine's render rate, happens off the real-time thread (`offline::build`), never here: this plan
/// is pure project data, with no filesystem or decode access (`yamaar-engine` builds it from `Project` alone).
///
/// `ratio` is the playback speed: 1 is the recorded pitch, 2 an octave up. A step plays at 1, and so does every note of a channel
/// without a root (`sampleRoot`, ADR-0016 §2).
#[derive(Clone, Debug, PartialEq)]
pub struct SampleHit {
    pub frame: i64,
    pub asset: String,
    pub start: i64,
    pub length: i64,
    pub ratio: f64,
    pub gl: f32,
    pub gr: f32,
}

/// A `SampleHit` after its asset has been resolved to decoded, render-rate audio (`offline::build`, off the
/// real-time thread): `idx` indexes the renderer's own resolved sample-voice list, exactly like `Hit::drum` indexes
/// the drum-voice list. `start`/`length` are already rescaled to that audio's own (engine-rate) frames.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ResolvedSampleHit {
    pub frame: i64,
    pub idx: usize,
    pub start: i64,
    pub length: i64,
    pub gl: f32,
    pub gr: f32,
}

/// Hits per project track index (`None` = master); `warnings` lists channels that cannot play.
pub struct RackPlan {
    pub hits: Vec<(Option<usize>, Hit)>,
    pub sample_hits: Vec<(Option<usize>, SampleHit)>,
    pub warnings: Vec<String>,
}

fn num(o: &Obj, k: &str, d: f64) -> f64 {
    o.get(k).map_or(d, |v| v.f64_or(d))
}

struct Chan {
    id: i64,
    drum: Option<yamaar_dsp::drums::Drum>,
    /// The project asset id a `source == "sample"` channel plays (ADR-0016); `None` for every other source, and also
    /// for a sample channel with no sample chosen yet (empty key — silent, not a warning: the model layer already
    /// refuses to create one without a valid asset, so this covers a channel edited by an older/other build only).
    sample: Option<String>,
    sample_start: i64,
    sample_length: i64,
    sample_gain: f64,
    sample_root: Option<f64>,
    /// Played by an instrument strip (`yamaar_model::rack_instruments`), not by hits.
    instrument: bool,
    volume: f64,
    pan: f64,
    route: i64,
    /// The Mixer Insert the channel plays into (0 = none).
    insert: i64,
    audible: bool,
}

/// The channels of a rack record, with who is heard worked out from Mute and Solo.
fn channels(rack: &Obj) -> Vec<Chan> {
    let raw_channels: Vec<&Obj> = rack
        .get("channels")
        .and_then(|v| v.as_arr())
        .unwrap_or(&[])
        .iter()
        .filter_map(|c| c.as_obj())
        .collect();
    let flag = |o: &Obj, k: &str| o.get(k).is_some_and(|v| v.bool_or(false));
    let any_solo = raw_channels.iter().any(|o| flag(o, "solo"));
    raw_channels
        .iter()
        .map(|&o| {
            let source = o.get("source").and_then(|v| v.as_str()).unwrap_or("");
            let sample = (source == "sample")
                .then(|| o.get("sample").and_then(|v| v.as_str()))
                .flatten()
                .filter(|s| !s.is_empty())
                .map(str::to_string);
            Chan {
                id: num(o, "id", -1.0) as i64,
                drum: yamaar_dsp::drums::Drum::from_source(source),
                sample,
                sample_start: num(o, "sampleStart", 0.0).max(0.0) as i64,
                sample_length: num(o, "sampleLength", 0.0).max(0.0) as i64,
                sample_gain: num(o, "sampleGain", 1.0).clamp(0.0, 1.25),
                sample_root: o
                    .get("sampleRoot")
                    .map(|v| v.f64_or(60.0).clamp(0.0, 127.0)),
                instrument: yamaar_model::rack_instruments::is_instrument(source),
                volume: num(o, "volume", 1.0).clamp(0.0, 1.25),
                pan: num(o, "pan", 0.0).clamp(-1.0, 1.0),
                route: num(o, "routeTrackId", -1.0) as i64,
                insert: yamaar_model::inserts::rack_channel_insert(o),
                audible: !flag(o, "mute") && (!any_solo || flag(o, "solo")),
            }
        })
        .collect()
}

impl Chan {
    /// The strip the channel plays into: a channel routed to Insert N plays into the strip of that Insert (the strip of its track, or
    /// the render-only strip of a stand-alone Insert, see `inserts::route_inserts`); with no Insert it plays into its routed track
    /// (the original's rule). `None` = the Master.
    fn destination(&self, project: &Project) -> Option<usize> {
        let find = |f: &dyn Fn(&yamaar_model::Track) -> bool| project.tracks.iter().position(f);
        (self.insert > 0)
            .then(|| find(&|t| t.insert_number == self.insert))
            .flatten()
            .or_else(|| find(&|t| t.id == self.route && self.route > 0))
    }

    /// Left and right gain of a hit of `velocity` (0..1). The sample's own gain (ADR-0016 `sampleGain`) is a separate trim from the
    /// channel's volume and pan, which place it in the mix exactly like a drum channel's.
    fn gains(&self, velocity: f64) -> (f32, f32) {
        let angle = (self.pan + 1.0) * std::f64::consts::FRAC_PI_4;
        let trim = self.sample.as_ref().map_or(1.0, |_| self.sample_gain) as f32;
        let gain = (velocity * self.volume * 0.6) as f32 * trim;
        (
            gain * angle.cos() as f32 * std::f32::consts::SQRT_2,
            gain * angle.sin() as f32 * std::f32::consts::SQRT_2,
        )
    }
}

/// What the live keyboard plays for a drum or sample channel ([`live_sound`]).
pub(crate) struct LiveSound {
    pub dest: Option<usize>,
    pub drum: Option<yamaar_dsp::drums::Drum>,
    pub sample: Option<String>,
    /// First frame and number of frames (0 = to the end) of the sample, at its own rate.
    pub range: (i64, i64),
    pub root: Option<f64>,
    /// Left and right gain at full velocity.
    pub gains: (f32, f32),
}

/// Channel `id` as the live keyboard plays it; `None` when it is muted, unknown or an instrument strip.
pub(crate) fn live_sound(project: &Project, id: i64) -> Option<LiveSound> {
    let rack = project.raw.get("rack")?.as_obj()?;
    let c = channels(rack).into_iter().find(|c| c.id == id)?;
    (c.audible && !c.instrument).then(|| LiveSound {
        dest: c.destination(project),
        drum: c.drum,
        gains: c.gains(1.0),
        range: (c.sample_start, c.sample_length),
        root: c.sample_root,
        sample: c.sample,
    })
}

/// Plans every hit of the project's pattern clips. Order inside a track is by time.
pub fn plan(project: &Project, bpm: f64, rate: f64) -> RackPlan {
    plan_timed(project, &yamaar_model::tempo::Clock::constant(bpm), rate)
}

/// [`plan`] in a song whose tempo may change.
pub fn plan_timed(project: &Project, clock: &yamaar_model::tempo::Clock, rate: f64) -> RackPlan {
    let mut plan = RackPlan {
        hits: Vec::new(),
        sample_hits: Vec::new(),
        warnings: Vec::new(),
    };
    let Some(rack) = project.raw.get("rack").and_then(|v| v.as_obj()) else {
        return plan;
    };
    let list = |k: &str| rack.get(k).and_then(|v| v.as_arr()).unwrap_or(&[]).to_vec();
    let chans = channels(rack);
    let mut warned: Vec<i64> = Vec::new();
    for clip in project.clips.iter().filter(|c| c.kind == ClipKind::Pattern) {
        let pid = clip.raw.get("patternId").map_or(-1.0, |v| v.f64_or(-1.0)) as i64;
        let offset = clip.raw.get("patternOffset").map_or(0.0, |v| v.f64_or(0.0));
        let Some(pat) = list("patterns")
            .into_iter()
            .filter_map(|p| p.as_obj().cloned())
            .find(|p| num(p, "id", -1.0) as i64 == pid)
        else {
            plan.warnings.push(format!(
                "clip {}: pattern {} does not exist; clip is silent",
                clip.id, pid
            ));
            continue;
        };
        let steps = (num(&pat, "steps", 16.0) as i64).clamp(1, 64);
        let pattern_beats = steps as f64 * STEP_BEATS;
        if !(clip.length > 0.0) || !clip.length.is_finite() || !clip.start.is_finite() {
            continue;
        }
        // The M of a pattern track silences the pattern clips on it (`rackFeedsTrack`: `pt->mute`). A pattern clip needs no
        // track to play (ADR-0001 / O-1): a clip on no track is Unassigned and plays through the rack channels' own routing,
        // never silently. A lane's Mute / Solo silence it as well (`clip_silenced_by_lane`), everywhere (ADR-0002).
        if project
            .tracks
            .iter()
            .any(|t| t.id == clip.track_id && t.mute)
        {
            continue;
        }
        if yamaar_model::lanes::clip_silenced_by_lane(project, clip) {
            continue;
        }
        let off = offset.rem_euclid(pattern_beats);
        let rows: Vec<&Obj> = pat
            .get("rows")
            .and_then(|v| v.as_arr())
            .unwrap_or(&[])
            .iter()
            .filter_map(|r| r.as_obj())
            .collect();
        for ch in &chans {
            let cid = ch.id;
            // a channel with notes in this pattern plays them; otherwise its active steps (the original's `channelHits`). Notes
            // drawn in the Piano Roll need no row of steps.
            let events = channel_notes(&pat, cid, pattern_beats).or_else(|| {
                let row = rows
                    .iter()
                    .find(|r| num(r, "channelId", -1.0) as i64 == cid)?;
                Some(step_events(row, steps, num(&pat, "swing", 0.0)))
            });
            let Some(events) = events.filter(|e| !e.is_empty()) else {
                continue;
            };
            if ch.instrument {
                continue;
            }
            if ch.drum.is_none() && ch.sample.is_none() {
                if !warned.contains(&cid) {
                    warned.push(cid);
                    plan.warnings.push(format!("rack channel {cid}: its sound source is not known to this build; channel is silent"));
                }
                continue;
            }
            if !ch.audible {
                continue;
            }
            let dest = ch.destination(project);
            for (rel_in_pattern, vel, pitch) in events {
                let ratio = match (pitch, ch.sample_root) {
                    (Some(p), Some(root)) => 2f64.powf((p - root) / 12.0),
                    _ => 1.0,
                };
                let (gl, gr) = ch.gains(vel);
                let mut rep = -off;
                while rep < clip.length - 1e-9 {
                    let rel = rep + rel_in_pattern;
                    if rel >= -1e-9 && rel < clip.length - 1e-9 {
                        let frame = clock.frames(clip.start + rel.max(0.0), rate);
                        if let Some(asset) = &ch.sample {
                            plan.sample_hits.push((
                                dest,
                                SampleHit {
                                    frame,
                                    asset: asset.clone(),
                                    start: ch.sample_start,
                                    length: ch.sample_length,
                                    ratio,
                                    gl,
                                    gr,
                                },
                            ));
                        } else if let Some(drum) = ch.drum {
                            plan.hits.push((
                                dest,
                                Hit {
                                    frame,
                                    drum: drum.index(),
                                    gl,
                                    gr,
                                },
                            ));
                        }
                    }
                    rep += pattern_beats;
                    if plan.hits.len() + plan.sample_hits.len() > 1 << 20 {
                        return plan;
                    }
                }
            }
        }
    }
    plan.hits.sort_by_key(|h| h.1.frame);
    plan.sample_hits.sort_by_key(|h| h.1.frame);
    plan
}

/// When something plays inside the pattern (beats), how loud (0..1) and, for a note, at which pitch.
type Event = (f64, f64, Option<f64>);

/// The active steps of a row, in step order.
fn step_events(row: &yamaar_core::Obj, steps: i64, swing: f64) -> Vec<Event> {
    let mut out = Vec::new();
    for s in row.get("steps").and_then(|v| v.as_arr()).unwrap_or(&[]) {
        let Some(a) = s.as_arr() else { continue };
        let k = a.first().map_or(-1.0, |v| v.f64_or(-1.0));
        if k < 0.0 || k as i64 >= steps || !a.get(2).is_none_or(|v| v.bool_or(true)) {
            continue;
        }
        let vel = a
            .get(1)
            .map_or(100.0, |v| v.f64_or(100.0))
            .clamp(1.0, 127.0)
            / 127.0;
        out.push((yamaar_model::rack::step_beat(k as usize, swing), vel, None));
    }
    out
}

/// The notes channel `channel` plays in a pattern, or `None` when it has no notes there.
/// Notes outside the pattern are dropped, like the repair on load.
fn channel_notes(pat: &yamaar_core::Obj, channel: i64, pattern_beats: f64) -> Option<Vec<Event>> {
    let set = pat
        .get("notes")
        .and_then(|v| v.as_arr())
        .unwrap_or(&[])
        .iter()
        .filter_map(|s| s.as_obj())
        .find(|s| num(s, "channelId", -1.0) as i64 == channel)?;
    let mut out = Vec::new();
    for no in set.get("notes").and_then(|v| v.as_arr()).unwrap_or(&[]) {
        let Some(a) = no.as_arr() else { continue };
        let start = a.get(2).map_or(0.0, |v| v.f64_or(0.0));
        let vel = a
            .get(1)
            .map_or(100.0, |v| v.f64_or(100.0))
            .clamp(1.0, 127.0)
            / 127.0;
        if start.is_finite() && start >= 0.0 && start < pattern_beats {
            out.push((start, vel, a.first().map(|v| v.f64_or(60.0))));
        }
    }
    if out.is_empty() {
        None
    } else {
        Some(out)
    }
}

/// Length in beats of the pattern `pattern_id` (its steps x [`STEP_BEATS`]); 4 beats (one bar of 16 steps) when it does not exist.
pub fn pattern_beats(project: &Project, pattern_id: i64) -> f64 {
    project
        .raw
        .get("rack")
        .and_then(|v| v.as_obj())
        .and_then(|r| r.get("patterns"))
        .and_then(|v| v.as_arr())
        .and_then(|a| {
            a.iter()
                .filter_map(|p| p.as_obj())
                .find(|p| num(p, "id", -1.0) as i64 == pattern_id)
        })
        .map_or(4.0, |p| {
            (num(p, "steps", 16.0) as i64).clamp(1, 64) as f64 * STEP_BEATS
        })
}

/// PAT mode ("the selected pattern plays", `CHANGES-BEATLAB-PAT-SONG.md`): the project as the engine must render it while only
/// the pattern `pattern_id` plays. Every clip is dropped, one Pattern clip of the whole pattern is put on a pattern track at
/// beat 0 (the first pattern track, un-muted, or a temporary one), no Solo applies and lanes do not silence it. The caller
/// loops the transport over `[0, pattern_beats)`. Rack channel mute / solo / volume / pan / routing, the mixer, inserts
/// and the master bus are those of the project. The input project is not changed; a missing pattern gives a silent project.
pub fn audition_project(project: &Project, pattern_id: i64) -> Project {
    let mut q = project.clone();
    q.clips.clear();
    yamaar_model::tempo::clear(&mut q);
    q.lanes_bypassed = true;
    for t in &mut q.tracks {
        t.solo = false;
    }
    let exists = project
        .raw
        .get("rack")
        .and_then(|v| v.as_obj())
        .and_then(|r| r.get("patterns"))
        .and_then(|v| v.as_arr())
        .is_some_and(|a| {
            a.iter()
                .filter_map(|p| p.as_obj())
                .any(|p| num(p, "id", -1.0) as i64 == pattern_id)
        });
    if !exists {
        return q;
    }
    let track = match q.tracks.iter_mut().find(|t| t.kind == TrackKind::Pattern) {
        Some(t) => {
            t.mute = false;
            t.id
        }
        None => {
            let id = q.tracks.iter().map(|t| t.id).max().unwrap_or(0) + 1;
            q.tracks.push(Track::new(id, "Pattern", TrackKind::Pattern));
            id
        }
    };
    let beats = pattern_beats(project, pattern_id);
    let mut c = Clip::new_audio(1, track, "", 0.0, beats);
    c.kind = ClipKind::Pattern;
    c.source_length = beats;
    c.raw
        .set("patternId", yamaar_core::Value::Num(pattern_id as f64));
    q.clips.push(c);
    q
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn empty_project_has_no_hits() {
        let p = Project::new("p", "p");
        let pl = plan(&p, 120.0, 48000.0);
        assert!(pl.hits.is_empty());
        assert!(pl.sample_hits.is_empty());
    }

    /// A rack channel with `source: "sample"` plays its asset at the step's beat, trimmed by `sampleGain`, cropped to
    /// `sampleStart`/`sampleLength`; it produces a `SampleHit`, never a drum `Hit`, and no "only the built-in voices"
    /// warning. An unknown non-drum, non-sample source still warns, so the new branch does not swallow that case.
    fn chan_obj(id: i64, source: &str, extra: &[(&str, yamaar_core::Value)]) -> yamaar_core::Value {
        use yamaar_core::Value as V;
        let mut o = Obj::new();
        o.set("id", V::Num(id as f64));
        o.set("source", V::Str(source.to_string()));
        o.set("volume", V::Num(1.0));
        o.set("pan", V::Num(0.0));
        o.set("mute", V::Bool(false));
        o.set("solo", V::Bool(false));
        o.set("routeTrackId", V::Num(-1.0));
        o.set("insert", V::Num(0.0));
        for (k, v) in extra {
            o.set(k, v.clone());
        }
        V::Obj(o)
    }

    fn row_obj(channel_id: i64, step: i64, vel: f64) -> yamaar_core::Value {
        use yamaar_core::Value as V;
        let mut row = Obj::new();
        row.set("channelId", V::Num(channel_id as f64));
        row.set(
            "steps",
            V::Arr(vec![V::Arr(vec![
                V::Num(step as f64),
                V::Num(vel),
                V::Bool(true),
            ])]),
        );
        V::Obj(row)
    }

    #[test]
    fn a_sample_channel_plays_its_asset_cropped_and_trimmed_while_an_unknown_source_still_warns() {
        use yamaar_core::Value as V;
        let mut p = Project::new("p", "p");
        let mut rack = Obj::new();
        rack.set(
            "channels",
            V::Arr(vec![
                chan_obj(
                    1,
                    "sample",
                    &[
                        ("sample", V::Str("kit/snare.wav".into())),
                        ("sampleStart", V::Num(100.0)),
                        ("sampleLength", V::Num(4000.0)),
                        ("sampleGain", V::Num(0.5)),
                    ],
                ),
                chan_obj(2, "mystery", &[]),
            ]),
        );
        let mut pattern = Obj::new();
        pattern.set("id", V::Num(1.0));
        pattern.set("steps", V::Num(16.0));
        pattern.set(
            "rows",
            V::Arr(vec![row_obj(1, 0, 100.0), row_obj(2, 0, 100.0)]),
        );
        rack.set("patterns", V::Arr(vec![V::Obj(pattern)]));
        p.raw.set("rack", V::Obj(rack));
        let mut pc = Clip::new_audio(1, -1, "", 0.0, 4.0);
        pc.kind = ClipKind::Pattern;
        pc.raw.set("patternId", yamaar_core::Value::Num(1.0));
        p.clips.push(pc);

        let pl = plan(&p, 120.0, 48000.0);
        assert_eq!(
            pl.hits.len(),
            0,
            "the sample channel must not become a drum Hit"
        );
        assert_eq!(pl.sample_hits.len(), 1);
        let (dest, h) = &pl.sample_hits[0];
        assert_eq!(
            *dest, None,
            "routeTrackId -1 and insert 0: no destination strip, plays into master"
        );
        assert_eq!(h.frame, 0);
        assert_eq!(h.asset, "kit/snare.wav");
        assert_eq!(h.start, 100);
        assert_eq!(h.length, 4000);
        // centre pan (gl == gr); gain = vel(100/127) * volume(1.0) * 0.6 * sampleGain(0.5)
        let expected = (100.0_f32 / 127.0) * 1.0 * 0.6 * 0.5;
        assert!(
            (h.gl - expected).abs() < 1e-5,
            "gl={}, expected={}",
            h.gl,
            expected
        );
        assert!(
            (h.gr - expected).abs() < 1e-5,
            "gr={}, expected={}",
            h.gr,
            expected
        );
        assert_eq!(
            pl.warnings.len(),
            1,
            "only the unknown-source channel warns"
        );
        assert!(pl.warnings[0].contains('2'));
    }
}
