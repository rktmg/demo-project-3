//! Effect chains, parameter automation and side-chains as typed edits (ADR-0008 / ADR-0007 family 5). Every function is
//! all-or-nothing: it checks everything first and changes the project only when the whole edit is valid. The unknown keys of an
//! effect, send or lane (plug-in state, curve shapes, ...) are kept.

use crate::ids::TrackId;
use crate::routing::ChannelRef;
use crate::strip;
use crate::{Effect, EffectKind, Project, TrackKind};
use yamaar_core::{capacity::try_grow, Obj, Value};

/// The curve shape of an automation point.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Curve {
    Linear,
    Smooth,
    Hold,
}

impl Curve {
    fn tag(self) -> &'static str {
        match self {
            Curve::Linear => "linear",
            Curve::Smooth => "smooth",
            Curve::Hold => "hold",
        }
    }
}

/// One automation point: `beat` >= 0, `value` 0..1 (the normalised parameter).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct AutoPoint {
    pub beat: f64,
    pub value: f64,
    /// `None` keeps the shape the lane already has at this beat (a new point is linear).
    pub curve: Option<Curve>,
}

/// What an automation lane drives.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AutoTarget {
    Volume(ChannelRef),
    Pan(ChannelRef),
    Send {
        channel: ChannelRef,
        send: i64,
    },
    /// Parameter `param` of effect `effect` on `channel` (a plug-in's parameter id for a hosted plug-in).
    Effect {
        channel: ChannelRef,
        effect: i64,
        param: i64,
    },
}

impl AutoTarget {
    /// The channel the driven control belongs to.
    pub fn channel(self) -> ChannelRef {
        match self {
            AutoTarget::Volume(c) | AutoTarget::Pan(c) => c,
            AutoTarget::Send { channel, .. } | AutoTarget::Effect { channel, .. } => channel,
        }
    }
}

fn no_track(t: TrackId) -> String {
    format!("Track {t} does not exist.")
}

pub fn next_effect_id(p: &Project) -> i64 {
    p.tracks
        .iter()
        .chain(p.insert_channels.iter())
        .flat_map(|t| t.effects.iter().map(|e| e.id))
        .max()
        .unwrap_or(0)
        + 1
}

/// Adds an effect of `kind` with `params` (each 0..1 and finite) at the end of the chain of `channel`. Returns its id.
pub fn add_effect(
    p: &mut Project,
    channel: ChannelRef,
    kind: EffectKind,
    params: Vec<f64>,
) -> Result<i64, String> {
    if params
        .iter()
        .any(|v| !v.is_finite() || !(0.0..=1.0).contains(v))
    {
        return Err("An effect parameter is a number from 0 to 1.".into());
    }
    let id = next_effect_id(p);
    strip::edit(p, channel, |t| {
        if t.kind == TrackKind::Master && kind == EffectKind::Synth {
            return Err("The Master cannot host an instrument.".into());
        }
        try_grow(&mut t.effects, 1, "an effect")?;
        t.effects.push(Effect::new(id, kind, params));
        Ok(id)
    })
}

/// True for a hosted plug-in that is an instrument (`raw.plugin.instrument`).
pub fn is_hosted_instrument(e: &Effect) -> bool {
    e.kind == EffectKind::Plugin
        && e.raw
            .get("plugin")
            .and_then(|v| v.as_obj())
            .and_then(|o| o.get("instrument"))
            .is_some_and(|v| v.bool_or(false))
}

/// Adds a hosted plug-in effect that the host built from its scan list (`effect.raw.plugin` names the class). Refused: not a
/// plug-in effect, no class identifier, an id already used, a missing track, a folder, a full chain, an instrument anywhere but
/// on a MIDI track, a second instrument. An instrument goes in front of the track's effects (after the built-in Synth); an
/// effect goes at the end. Returns the effect's id.
pub fn add_hosted_effect(
    p: &mut Project,
    channel: ChannelRef,
    effect: Effect,
) -> Result<i64, String> {
    if effect.kind != EffectKind::Plugin {
        return Err("Only a plug-in effect can be added this way.".into());
    }
    let named = effect
        .raw
        .get("plugin")
        .and_then(|v| v.as_obj())
        .and_then(|o| o.get("identifier"))
        .and_then(|v| v.as_str().map(str::to_string))
        .is_some_and(|s| !s.is_empty());
    if !named {
        return Err("The plug-in has no class identifier.".into());
    }
    if effect.id <= 0
        || p.tracks
            .iter()
            .chain(p.insert_channels.iter())
            .any(|t| t.effects.iter().any(|e| e.id == effect.id))
    {
        return Err(format!("Effect id {} is not free.", effect.id));
    }
    let instrument = is_hosted_instrument(&effect);
    let id = effect.id;
    strip::edit(p, channel, |t| {
        if t.kind == TrackKind::Folder {
            return Err("A folder has no inserts.".into());
        }
        try_grow(&mut t.effects, 1, "an effect")?;
        if instrument {
            if t.kind != TrackKind::Midi {
                return Err(
                    "An instrument plug-in plays MIDI notes: add it to a MIDI track.".into(),
                );
            }
            if t.effects.iter().any(is_hosted_instrument) {
                return Err(
                    "This track already has an instrument plug-in; remove it first.".into(),
                );
            }
            let at = t
                .effects
                .iter()
                .take_while(|e| e.kind == EffectKind::Synth)
                .count();
            t.effects.insert(at, effect);
        } else {
            t.effects.push(effect);
        }
        Ok(id)
    })
}

/// Removes an effect (with its own automation and side-chain setting). Other tracks' side-chains are unaffected.
pub fn remove_effect(p: &mut Project, channel: ChannelRef, effect: i64) -> Result<(), String> {
    strip::edit(p, channel, |t| {
        let n = t.effects.len();
        t.effects.retain(|e| e.id != effect);
        if t.effects.len() == n {
            return Err(format!("Effect {effect} is not on {channel}."));
        }
        Ok(())
    })
}

/// Moves an effect to position `to` of its chain (clamped to the end).
pub fn move_effect(
    p: &mut Project,
    channel: ChannelRef,
    effect: i64,
    to: usize,
) -> Result<(), String> {
    strip::edit(p, channel, |t| {
        let from = t
            .effects
            .iter()
            .position(|e| e.id == effect)
            .ok_or_else(|| format!("Effect {effect} is not on {channel}."))?;
        let before = t.effects.clone();
        let e = t.effects.remove(from);
        t.effects.insert(to.min(t.effects.len()), e);
        // a hosted instrument is the source of the chain: it stays first and no effect goes above it
        let first = |v: &[Effect]| v.iter().position(|e| e.kind != EffectKind::Synth);
        if let Some(i) = t.effects.iter().position(is_hosted_instrument) {
            if Some(i) != first(&t.effects) {
                t.effects = before;
                return Err("An instrument plug-in stays first in the chain.".into());
            }
        }
        Ok(())
    })
}

/// Switches an effect on/off and bypasses it, and sets its parameters (same count as now, each 0..1).
pub fn set_effect(
    p: &mut Project,
    channel: ChannelRef,
    effect: i64,
    enabled: bool,
    bypassed: bool,
    params: Option<Vec<f64>>,
) -> Result<(), String> {
    strip::edit(p, channel, |t| {
        let e = t
            .effects
            .iter_mut()
            .find(|e| e.id == effect)
            .ok_or_else(|| format!("Effect {effect} is not on {channel}."))?;
        if let Some(v) = &params {
            if v.len() != e.params.len() {
                return Err(format!(
                    "Effect {effect} has {} parameters, not {}.",
                    e.params.len(),
                    v.len()
                ));
            }
            if v.iter().any(|x| !x.is_finite() || !(0.0..=1.0).contains(x)) {
                return Err("An effect parameter is a number from 0 to 1.".into());
            }
        }
        e.enabled = enabled;
        e.bypassed = bypassed;
        if let Some(v) = params {
            e.params = v;
        }
        Ok(())
    })
}

/// Sets (`Some(source)`) or clears (`None`) the side-chain key of an effect. Refused: an unknown source, the effect's own channel
/// (use `None`: it listens to its own input), the Master, and any source that would make a loop: the source's signal must not
/// already depend on the channel that owns the effect (through sends, outputs, folders or other side-chains).
pub fn set_sidechain(
    p: &mut Project,
    channel: ChannelRef,
    effect: i64,
    source: Option<TrackId>,
) -> Result<(), String> {
    if let Some(s) = source {
        match p.track(s.get()).map(|t| &t.kind) {
            None => return Err(no_track(s)),
            Some(TrackKind::Master) => {
                return Err("The Master cannot be a side-chain source.".into())
            }
            _ => {}
        }
        if strip::resolve(p, channel) == ChannelRef::from(s) {
            return Err(
                "An effect already listens to its own track; choose another source or none.".into(),
            );
        }
        if crate::routing::would_cycle(p, s.get(), strip::resolve(p, channel).node()) {
            return Err(format!(
                "A side-chain from track {s} into {channel} would make a loop (track {s} already depends on {channel})."
            ));
        }
    }
    strip::edit(p, channel, |t| {
        let e = t
            .effects
            .iter_mut()
            .find(|e| e.id == effect)
            .ok_or_else(|| format!("Effect {effect} is not on {channel}."))?;
        match source {
            Some(s) => {
                let mut o = e
                    .raw
                    .get("sidechain")
                    .and_then(|v| v.as_obj())
                    .cloned()
                    .unwrap_or_default();
                o.set("enabled", Value::Bool(true));
                o.set("track", Value::Num(s.get() as f64));
                e.raw.set("sidechain", Value::Obj(o));
            }
            None => {
                if let Some(Value::Obj(o)) = e.raw.get_mut("sidechain") {
                    o.set("track", Value::Num(-1.0));
                }
            }
        }
        Ok(())
    })
}

/// The shape each point of the lane `old` has, by beat.
fn shapes(old: Option<&Value>) -> Vec<(f64, String)> {
    old.and_then(Value::as_arr)
        .map(|a| {
            a.iter()
                .filter_map(Value::as_obj)
                .filter_map(|o| {
                    Some((
                        o.get("beat")?.f64_or(0.0),
                        o.get("curve")?.as_str()?.to_string(),
                    ))
                })
                .collect()
        })
        .unwrap_or_default()
}

fn points_value(points: &[AutoPoint], old: Option<&Value>) -> Value {
    let old = shapes(old);
    Value::Arr(
        points
            .iter()
            .map(|p| {
                let mut o = Obj::new();
                o.set("beat", Value::Num(p.beat));
                o.set("value", Value::Num(p.value));
                let curve = match p.curve {
                    Some(c) => c.tag().to_string(),
                    None => old
                        .iter()
                        .find(|(b, _)| (b - p.beat).abs() < 1e-9)
                        .map_or("linear".to_string(), |s| s.1.clone()),
                };
                o.set("curve", Value::Str(curve));
                Value::Obj(o)
            })
            .collect(),
    )
}

/// A curve as it is stored (`[{beat, value, curve}]`).
pub fn curve_value(points: &[AutoPoint]) -> Value {
    points_value(points, None)
}

/// A stored curve in the order of its beats.
pub fn read_curve(v: Option<&Value>) -> Vec<AutoPoint> {
    let one = |o: &Obj| {
        let num = |k: &str| o.get(k).map_or(0.0, |v| v.f64_or(0.0));
        AutoPoint {
            beat: num("beat").max(0.0),
            value: num("value").clamp(0.0, 1.0),
            curve: Some(match o.get("curve").and_then(Value::as_str) {
                Some("smooth") => Curve::Smooth,
                Some("hold") => Curve::Hold,
                _ => Curve::Linear,
            }),
        }
    };
    let list = v.and_then(Value::as_arr).unwrap_or(&[]);
    let mut out: Vec<AutoPoint> = list.iter().filter_map(Value::as_obj).map(one).collect();
    out.retain(|p| p.beat.is_finite() && p.value.is_finite());
    out.sort_by(|a, b| a.beat.total_cmp(&b.beat));
    out
}

/// Every point needs a finite beat >= 0 and a value in 0..1, and the beats must be strictly increasing.
pub(crate) fn check_points(points: &[AutoPoint]) -> Result<(), String> {
    for (i, pt) in points.iter().enumerate() {
        if !(pt.beat.is_finite()
            && pt.beat >= 0.0
            && pt.value.is_finite()
            && (0.0..=1.0).contains(&pt.value))
        {
            return Err(
                "An automation point needs a beat of 0 or more and a value from 0 to 1.".into(),
            );
        }
        if i > 0 && pt.beat <= points[i - 1].beat {
            return Err("Automation points must be in increasing beat order, one per beat.".into());
        }
    }
    Ok(())
}

/// Replaces the points of an automation lane (empty = no lane); the points are checked as in [`check_points`].
pub fn set_automation(
    p: &mut Project,
    target: AutoTarget,
    points: Vec<AutoPoint>,
) -> Result<(), String> {
    check_points(&points)?;
    let put = |raw: &mut Obj, key: &str| {
        if points.is_empty() {
            raw.remove(key);
        } else {
            let v = points_value(&points, raw.get(key));
            raw.set(key, v);
        }
    };
    match target {
        AutoTarget::Volume(ch) => strip::edit(p, ch, |t| {
            put(&mut t.raw, "automation");
            Ok(())
        }),
        AutoTarget::Pan(ch) => strip::edit(p, ch, |t| {
            put(&mut t.raw, "panAutomation");
            Ok(())
        }),
        AutoTarget::Send { channel, send } => strip::edit(p, channel, |t| {
            let s = t
                .sends
                .iter_mut()
                .find(|s| s.id == send)
                .ok_or_else(|| format!("There is no send {send} on {channel}."))?;
            put(&mut s.raw, "automation");
            Ok(())
        }),
        AutoTarget::Effect {
            channel,
            effect,
            param,
        } => strip::edit(p, channel, |t| {
            let e = t
                .effects
                .iter_mut()
                .find(|e| e.id == effect)
                .ok_or_else(|| format!("Effect {effect} is not on {channel}."))?;
            if param < 0 || (e.kind != EffectKind::Plugin && param as usize >= e.params.len()) {
                return Err(format!("Effect {effect} has no parameter {param}."));
            }
            let key = if e.kind == EffectKind::Plugin {
                "paramId"
            } else {
                "param"
            };
            let mut lanes: Vec<Obj> = e
                .raw
                .get("automation")
                .and_then(|v| v.as_arr())
                .unwrap_or(&[])
                .iter()
                .filter_map(|v| v.as_obj().cloned())
                .collect();
            let at = lanes
                .iter()
                .position(|o| o.get(key).map(|v| v.f64_or(-1.0)) == Some(param as f64));
            match (at, points.is_empty()) {
                (Some(i), true) => {
                    lanes.remove(i);
                }
                (Some(i), false) => {
                    let v = points_value(&points, lanes[i].get("points"));
                    lanes[i].set("points", v)
                }
                (None, true) => {}
                (None, false) => {
                    let mut o = Obj::new();
                    o.set(key, Value::Num(param as f64));
                    o.set("points", points_value(&points, None));
                    lanes.push(o);
                    lanes.sort_by_key(|o| o.get(key).map_or(0, |v| v.f64_or(0.0) as i64));
                }
            }
            if lanes.is_empty() {
                e.raw.remove("automation");
            } else {
                e.raw.set(
                    "automation",
                    Value::Arr(lanes.into_iter().map(Value::Obj).collect()),
                );
            }
            Ok(())
        }),
    }
}

fn read_pts(v: Option<&Value>) -> Vec<(f64, f64)> {
    v.and_then(Value::as_arr)
        .map(|a| {
            a.iter()
                .filter_map(Value::as_obj)
                .map(|o| {
                    (
                        o.get("beat").map_or(0.0, |v| v.f64_or(0.0)),
                        o.get("value").map_or(0.0, |v| v.f64_or(0.0)),
                    )
                })
                .collect()
        })
        .unwrap_or_default()
}

/// The points of the lane with their curve shapes (`None` for a shape this build does not know; it is kept when the point is
/// not touched). None when the target does not exist.
pub fn lane_full(p: &Project, target: AutoTarget) -> Option<Vec<AutoPoint>> {
    let pts = lane_points(p, target)?;
    let raw: Option<&Value> = match target {
        AutoTarget::Volume(ch) => strip::strip(p, ch).and_then(|t| t.raw.get("automation")),
        AutoTarget::Pan(ch) => strip::strip(p, ch).and_then(|t| t.raw.get("panAutomation")),
        AutoTarget::Send { channel, send } => strip::strip(p, channel)?
            .sends
            .iter()
            .find(|s| s.id == send)?
            .raw
            .get("automation"),
        // a lane of an effect: shapes are looked up by beat below
        AutoTarget::Effect { .. } => None,
    };
    let shapes_here = match (target, raw) {
        (
            AutoTarget::Effect {
                channel,
                effect,
                param,
            },
            _,
        ) => {
            let e = strip::strip(p, channel)?
                .effects
                .iter()
                .find(|e| e.id == effect)?;
            let key = if e.kind == EffectKind::Plugin {
                "paramId"
            } else {
                "param"
            };
            e.raw
                .get("automation")
                .and_then(Value::as_arr)
                .and_then(|a| {
                    a.iter()
                        .filter_map(Value::as_obj)
                        .find(|l| l.get(key).map(|v| v.f64_or(-1.0) as i64) == Some(param))
                })
                .and_then(|l| l.get("points"))
                .map(|v| shapes(Some(v)))
                .unwrap_or_default()
        }
        (_, r) => shapes(r),
    };
    Some(
        pts.into_iter()
            .map(|(beat, value)| {
                let tag = shapes_here
                    .iter()
                    .find(|(b, _)| (b - beat).abs() < 1e-9)
                    .map(|s| s.1.as_str());
                let curve = match tag {
                    Some("smooth") => Some(Curve::Smooth),
                    Some("hold") => Some(Curve::Hold),
                    Some("linear") | None => Some(Curve::Linear),
                    Some(_) => None,
                };
                AutoPoint { beat, value, curve }
            })
            .collect(),
    )
}

/// Adds one point to a lane (a new lane when it had none). Refused: a bad beat or value, a point already at that beat.
pub fn add_point(p: &mut Project, target: AutoTarget, point: AutoPoint) -> Result<(), String> {
    let mut v = lane_full(p, target).ok_or("That automation target does not exist.")?;
    if v.iter().any(|x| (x.beat - point.beat).abs() < 1e-9) {
        return Err("There is already an automation point at that beat.".into());
    }
    v.push(point);
    v.sort_by(|a, b| a.beat.total_cmp(&b.beat));
    set_automation(p, target, v)
}

/// Moves point `index` to (`beat`, `value`). It keeps its curve. Refused: no such point, a bad beat or value, or a move across a
/// neighbour (the order of the points does not change).
pub fn move_point(
    p: &mut Project,
    target: AutoTarget,
    index: usize,
    beat: f64,
    value: f64,
) -> Result<(), String> {
    let mut v = lane_full(p, target).ok_or("That automation target does not exist.")?;
    let pt = v
        .get_mut(index)
        .ok_or("There is no such automation point.")?;
    pt.beat = beat;
    pt.value = value;
    set_automation(p, target, v)
}

/// Deletes point `index` (the lane disappears with its last point).
pub fn delete_point(p: &mut Project, target: AutoTarget, index: usize) -> Result<(), String> {
    let mut v = lane_full(p, target).ok_or("That automation target does not exist.")?;
    if index >= v.len() {
        return Err("There is no such automation point.".into());
    }
    v.remove(index);
    set_automation(p, target, v)
}

/// Sets the curve shape of point `index` (how the lane runs from it to the next point).
pub fn set_point_curve(
    p: &mut Project,
    target: AutoTarget,
    index: usize,
    curve: Curve,
) -> Result<(), String> {
    let mut v = lane_full(p, target).ok_or("That automation target does not exist.")?;
    v.get_mut(index)
        .ok_or("There is no such automation point.")?
        .curve = Some(curve);
    set_automation(p, target, v)
}

/// The (beat, value) points of the lane `target` as the project holds them; None when the target does not exist.
pub fn lane_points(p: &Project, target: AutoTarget) -> Option<Vec<(f64, f64)>> {
    if !strip::exists(p, target.channel()) {
        return None;
    }
    Some(match target {
        AutoTarget::Volume(ch) => {
            read_pts(strip::strip(p, ch).and_then(|t| t.raw.get("automation")))
        }
        AutoTarget::Pan(ch) => {
            read_pts(strip::strip(p, ch).and_then(|t| t.raw.get("panAutomation")))
        }
        AutoTarget::Send { channel, send } => read_pts(
            strip::strip(p, channel)?
                .sends
                .iter()
                .find(|s| s.id == send)?
                .raw
                .get("automation"),
        ),
        AutoTarget::Effect {
            channel,
            effect,
            param,
        } => {
            let e = strip::strip(p, channel)?
                .effects
                .iter()
                .find(|e| e.id == effect)?;
            let key = if e.kind == EffectKind::Plugin {
                "paramId"
            } else {
                "param"
            };
            e.raw
                .get("automation")
                .and_then(Value::as_arr)
                .and_then(|a| {
                    a.iter()
                        .filter_map(Value::as_obj)
                        .find(|o| o.get(key).map(|v| v.f64_or(-1.0)) == Some(param as f64))
                })
                .map(|o| read_pts(o.get("points")))
                .unwrap_or_default()
        }
    })
}

/// The ids of the parameters that have a lane on effect `effect` of `channel`.
pub fn lane_params(p: &Project, channel: ChannelRef, effect: i64) -> Vec<i64> {
    let Some(e) = strip::strip(p, channel).and_then(|t| t.effects.iter().find(|e| e.id == effect))
    else {
        return Vec::new();
    };
    let key = if e.kind == EffectKind::Plugin {
        "paramId"
    } else {
        "param"
    };
    e.raw
        .get("automation")
        .and_then(Value::as_arr)
        .map(|a| {
            a.iter()
                .filter_map(Value::as_obj)
                .filter_map(|o| o.get(key).map(|v| v.f64_or(-1.0) as i64))
                .collect()
        })
        .unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Send, Track};

    fn project() -> Project {
        let mut p = Project::new("t", "T");
        for (id, n) in [(1, "A"), (2, "B"), (3, "C")] {
            p.tracks.push(Track::new(id, n, TrackKind::Audio));
        }
        p.tracks.push(Track::new(9, "Ret", TrackKind::Return));
        p.tracks.push(Track::new(100, "Master", TrackKind::Master));
        p.tracks[0].sends.push(Send::new(1, 9, 0.5, false));
        p
    }
    fn t(n: i64) -> TrackId {
        TrackId::new(n)
    }

    #[test]
    fn chain_edits_validate_and_keep_unknown_keys() {
        let mut p = project();
        let a = add_effect(&mut p, t(1).into(), EffectKind::Compressor, vec![0.5, 0.5]).unwrap();
        let b = add_effect(&mut p, t(1).into(), EffectKind::Reverb, vec![0.3]).unwrap();
        p.tracks[0].effects[0]
            .raw
            .set("pluginState", Value::Str("blob".into()));
        assert!(add_effect(&mut p, t(1).into(), EffectKind::Delay, vec![1.5]).is_err());
        assert!(add_effect(&mut p, t(77).into(), EffectKind::Delay, vec![]).is_err());
        assert!(add_effect(&mut p, t(100).into(), EffectKind::Synth, vec![]).is_err());
        move_effect(&mut p, t(1).into(), b, 0).unwrap();
        assert_eq!(p.tracks[0].effects[0].id, b);
        set_effect(&mut p, t(1).into(), a, true, true, Some(vec![0.1, 0.9])).unwrap();
        assert!(p.tracks[0].effects[1].bypassed);
        assert!(
            set_effect(&mut p, t(1).into(), a, true, false, Some(vec![0.1])).is_err(),
            "wrong count"
        );
        assert!(set_effect(&mut p, t(1).into(), a, true, false, Some(vec![0.1, 2.0])).is_err());
        assert_eq!(
            p.tracks[0].effects[1]
                .raw
                .get("pluginState")
                .and_then(|v| v.as_str()),
            Some("blob")
        );
        remove_effect(&mut p, t(1).into(), b).unwrap();
        assert!(remove_effect(&mut p, t(1).into(), b).is_err());
        // Campaign 9: a track's chain has no fixed length (it used to stop at 32)
        for _ in 0..200 {
            add_effect(&mut p, t(2).into(), EffectKind::Delay, vec![0.5]).unwrap();
        }
        assert_eq!(p.tracks[1].effects.len(), 200);
    }

    #[test]
    fn sidechains_are_validated_and_loops_are_refused() {
        let mut p = project();
        let a = add_effect(&mut p, t(1).into(), EffectKind::Compressor, vec![0.5]).unwrap();
        let b = add_effect(&mut p, t(2).into(), EffectKind::Compressor, vec![0.5]).unwrap();
        set_sidechain(&mut p, t(1).into(), a, Some(t(2))).unwrap(); // B's signal keys A's compressor
        assert_eq!(p.tracks[0].effects[0].sidechain_source(), Some(2));
        assert!(
            set_sidechain(&mut p, t(2).into(), b, Some(t(1))).is_err(),
            "A depends on B: B keyed on A is a loop"
        );
        assert!(
            set_sidechain(&mut p, t(1).into(), a, Some(t(1))).is_err(),
            "its own track"
        );
        assert!(
            set_sidechain(&mut p, t(1).into(), a, Some(t(100))).is_err(),
            "the Master"
        );
        assert!(
            set_sidechain(&mut p, t(1).into(), a, Some(t(55))).is_err(),
            "unknown"
        );
        // a longer chain: C keys B's compressor, then A cannot key C's
        let c = add_effect(&mut p, t(3).into(), EffectKind::Compressor, vec![0.5]).unwrap();
        set_sidechain(&mut p, t(2).into(), b, Some(t(3))).unwrap();
        assert!(
            set_sidechain(&mut p, t(3).into(), c, Some(t(1))).is_err(),
            "C -> B -> A -> C"
        );
        // through a send: A sends to Ret. Ret's compressor keyed on A adds nothing new (A already feeds Ret) ...
        let r = add_effect(&mut p, t(9).into(), EffectKind::Compressor, vec![0.5]).unwrap();
        set_sidechain(&mut p, t(9).into(), r, Some(t(1))).unwrap();
        // ... but A's compressor keyed on Ret would be a loop (A -> Ret -> A)
        set_sidechain(&mut p, t(1).into(), a, None).unwrap();
        assert!(set_sidechain(&mut p, t(1).into(), a, Some(t(9))).is_err());
    }

    #[test]
    fn clearing_a_sidechain_keeps_the_record() {
        let mut p = project();
        let a = add_effect(&mut p, t(1).into(), EffectKind::Compressor, vec![0.5]).unwrap();
        set_sidechain(&mut p, t(1).into(), a, Some(t(2))).unwrap();
        set_sidechain(&mut p, t(1).into(), a, None).unwrap();
        assert_eq!(p.tracks[0].effects[0].sidechain_source(), None);
    }

    #[test]
    fn automation_lanes_validate_and_replace() {
        let mut p = project();
        let e = add_effect(&mut p, t(1).into(), EffectKind::Reverb, vec![0.2, 0.4]).unwrap();
        let pts = vec![
            AutoPoint {
                beat: 0.0,
                value: 0.0,
                curve: Some(Curve::Linear),
            },
            AutoPoint {
                beat: 4.0,
                value: 1.0,
                curve: Some(Curve::Smooth),
            },
        ];
        set_automation(&mut p, AutoTarget::Volume(t(1).into()), pts.clone()).unwrap();
        set_automation(&mut p, AutoTarget::Pan(t(1).into()), pts.clone()).unwrap();
        set_automation(
            &mut p,
            AutoTarget::Send {
                channel: t(1).into(),
                send: 1,
            },
            pts.clone(),
        )
        .unwrap();
        set_automation(
            &mut p,
            AutoTarget::Effect {
                channel: t(1).into(),
                effect: e,
                param: 1,
            },
            pts.clone(),
        )
        .unwrap();
        assert!(
            p.tracks[0].raw.get("automation").is_some()
                && p.tracks[0].raw.get("panAutomation").is_some()
        );
        assert!(p.tracks[0].sends[0].raw.get("automation").is_some());
        assert_eq!(
            p.tracks[0].effects[0]
                .raw
                .get("automation")
                .and_then(|v| v.as_arr())
                .map(|a| a.len()),
            Some(1)
        );
        let snap = p.clone();
        for bad in [
            vec![AutoPoint {
                beat: -1.0,
                value: 0.5,
                curve: Some(Curve::Hold),
            }],
            vec![AutoPoint {
                beat: 1.0,
                value: 1.5,
                curve: Some(Curve::Hold),
            }],
            vec![
                AutoPoint {
                    beat: 2.0,
                    value: 0.5,
                    curve: Some(Curve::Hold),
                },
                AutoPoint {
                    beat: 2.0,
                    value: 0.6,
                    curve: Some(Curve::Hold),
                },
            ],
        ] {
            assert!(set_automation(&mut p, AutoTarget::Volume(t(1).into()), bad).is_err());
        }
        assert!(set_automation(
            &mut p,
            AutoTarget::Effect {
                channel: t(1).into(),
                effect: e,
                param: 9
            },
            pts.clone()
        )
        .is_err());
        assert!(set_automation(
            &mut p,
            AutoTarget::Send {
                channel: t(1).into(),
                send: 99
            },
            pts
        )
        .is_err());
        assert_eq!(p, snap);
        set_automation(
            &mut p,
            AutoTarget::Effect {
                channel: t(1).into(),
                effect: e,
                param: 1,
            },
            vec![],
        )
        .unwrap();
        assert!(p.tracks[0].effects[0].raw.get("automation").is_none());
    }
}
