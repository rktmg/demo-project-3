//! Automation clips (ADR-0025): a curve for one control, placed on the arrangement like any other clip. While the clip lasts it
//! drives the control; after it the control keeps the clip's last value until the next clip of that control starts. A control that
//! also has an automation lane follows the lane wherever no clip plays.
//!
//! A clip of type `automation`: `automationTarget` says which control, `automationPoints` is the curve (beats from the start of the
//! clip's content), `patternOffset` how much of the start is trimmed away, as for a pattern clip. Older versions keep such a clip
//! untouched and do not play it. The engine never sees one: [`resolve`] writes what the clips play into the lanes of a copy.

use crate::fx::{self, AutoPoint, AutoTarget, Curve};
use crate::ids::ClipId;
use crate::routing::ChannelRef;
use crate::{lanes, strip, Clip, ClipKind, Project, Track, TrackKind};
use yamaar_core::{Obj, Value};

const TARGET: &str = "automationTarget";
const POINTS: &str = "automationPoints";
const OFFSET: &str = "patternOffset";
/// Points nearer than this are one moment for the ear (well below a sample): two of them make a jump.
const JUMP: f64 = 1e-7;
/// The name of the track that takes automation clips in Studio Mode.
const TRACK_NAME: &str = "Automation";

fn target_value(t: AutoTarget) -> Value {
    let mut o = Obj::new();
    let mut num = |k: &str, v: i64| o.set(k, Value::Num(v as f64));
    match t.channel() {
        ChannelRef::TrackStrip(id) => num("track", id),
        ChannelRef::Insert(n) => num("insert", n),
    }
    match t {
        AutoTarget::Volume(_) | AutoTarget::Pan(_) => {}
        AutoTarget::Send { send, .. } => num("send", send),
        AutoTarget::Effect { effect, param, .. } => {
            num("effect", effect);
            num("param", param);
        }
    }
    let control = match t {
        AutoTarget::Volume(_) => "volume",
        AutoTarget::Pan(_) => "pan",
        AutoTarget::Send { .. } => "send",
        AutoTarget::Effect { .. } => "effect",
    };
    o.set("control", Value::Str(control.into()));
    Value::Obj(o)
}

/// A control as [`write_target`] stores it. `None` for one this version does not know.
pub fn read_target(v: &Value) -> Option<AutoTarget> {
    let o = v.as_obj()?;
    let num = |k: &str| Some(o.get(k)?.as_f64()? as i64);
    let channel = match (num("track"), num("insert")) {
        (Some(t), _) => ChannelRef::TrackStrip(t),
        (None, Some(n)) => ChannelRef::Insert(n),
        _ => return None,
    };
    Some(match o.get("control")?.as_str()? {
        "volume" => AutoTarget::Volume(channel),
        "pan" => AutoTarget::Pan(channel),
        "send" => AutoTarget::Send {
            channel,
            send: num("send")?,
        },
        "effect" => AutoTarget::Effect {
            channel,
            effect: num("effect")?,
            param: num("param")?,
        },
        _ => return None,
    })
}

/// Stores a control in `o` under `key`.
pub fn write_target(o: &mut Obj, key: &str, t: AutoTarget) {
    o.set(key, target_value(t));
}

/// The control clip `c` drives; `None` for any other clip.
pub fn target_of(c: &Clip) -> Option<AutoTarget> {
    (c.kind == ClipKind::Automation).then(|| read_target(c.raw.get(TARGET)?))?
}

/// The curve of an automation clip, in beats from the start of its content.
pub fn points_of(c: &Clip) -> Vec<AutoPoint> {
    fx::read_curve(c.raw.get(POINTS))
}

/// Beats of the content before the clip's first beat.
pub fn offset_of(c: &Clip) -> f64 {
    let v = c.raw.get(OFFSET).map_or(0.0, |v| v.f64_or(0.0));
    if v.is_finite() {
        v.max(0.0)
    } else {
        0.0
    }
}

fn check(points: &[AutoPoint]) -> Result<(), String> {
    if points.is_empty() {
        return Err("An automation clip needs at least one point.".into());
    }
    fx::check_points(points)
}

/// The value control `t` has without automation, 0..1. `None`: a hosted plug-in's parameter (the plug-in keeps it) or no such
/// control.
pub fn rest_value(p: &Project, t: AutoTarget) -> Option<f64> {
    if !strip::exists(p, t.channel()) {
        return None;
    }
    let s = strip::strip(p, t.channel());
    let level = |v: f64| (v / 1.25).clamp(0.0, 1.0);
    Some(match t {
        AutoTarget::Volume(ch) | AutoTarget::Pan(ch) => {
            let (volume, pan) = match (s, strip::resolve(p, ch)) {
                (Some(s), _) => (s.volume, s.pan),
                (None, ChannelRef::Insert(n)) => {
                    let i = crate::inserts::insert_settings(p, n);
                    (i.volume, i.pan)
                }
                _ => return None,
            };
            match t {
                AutoTarget::Volume(_) => level(volume),
                _ => ((pan + 1.0) / 2.0).clamp(0.0, 1.0),
            }
        }
        AutoTarget::Send { send, .. } => level(s?.sends.iter().find(|x| x.id == send)?.level),
        AutoTarget::Effect { effect, param, .. } => {
            let e = s?.effects.iter().find(|e| e.id == effect)?;
            if e.kind == crate::EffectKind::Plugin {
                return None;
            }
            e.params.get(usize::try_from(param).ok()?)?.clamp(0.0, 1.0)
        }
    })
}

/// Every control that has an automation lane, channel by channel.
pub fn automated(p: &Project) -> Vec<AutoTarget> {
    let mut out = Vec::new();
    let tracks = p.tracks.iter().map(|t| (ChannelRef::TrackStrip(t.id), t));
    let inserts = p
        .insert_channels
        .iter()
        .map(|t| (ChannelRef::Insert(t.id), t));
    for (ch, t) in tracks.chain(inserts) {
        out.extend([AutoTarget::Volume(ch), AutoTarget::Pan(ch)]);
        out.extend(t.sends.iter().map(|s| AutoTarget::Send {
            channel: ch,
            send: s.id,
        }));
        for e in &t.effects {
            let lanes = fx::lane_params(p, ch, e.id);
            out.extend(lanes.into_iter().map(|param| AutoTarget::Effect {
                channel: ch,
                effect: e.id,
                param,
            }));
        }
    }
    out.retain(|t| fx::lane_points(p, *t).is_some_and(|v| !v.is_empty()));
    out
}

/// True when a lane or an automation clip moves control `t`.
pub fn is_automated(p: &Project, t: AutoTarget) -> bool {
    fx::lane_points(p, t).is_some_and(|v| !v.is_empty())
        || p.clips.iter().any(|c| target_of(c) == Some(t))
}

/// Moves control `t` itself (not its automation) to `value`, 0..1: a fader, a pan, a send level or a knob of a built-in effect. A
/// hosted plug-in keeps its own parameters.
pub fn set_control(p: &mut Project, t: AutoTarget, value: f64) -> Result<(), String> {
    if !value.is_finite() {
        return Err("A control needs a number from 0 to 1.".into());
    }
    let v = value.clamp(0.0, 1.0);
    let gone = || "The control does not exist any more.".to_string();
    if rest_value(p, t).is_none() {
        return Err(gone());
    }
    let ch = strip::resolve(p, t.channel());
    let place = |volume: &mut f64, pan: &mut f64| match t {
        AutoTarget::Volume(_) => *volume = v * 1.25,
        _ => *pan = v * 2.0 - 1.0,
    };
    match (t, ch) {
        (AutoTarget::Volume(_) | AutoTarget::Pan(_), ChannelRef::Insert(n)) => {
            let mut s = crate::inserts::insert_settings(p, n);
            place(&mut s.volume, &mut s.pan);
            crate::inserts::set_insert_settings(p, n, s)
        }
        _ => strip::edit(p, ch, |s| {
            match t {
                AutoTarget::Volume(_) | AutoTarget::Pan(_) => place(&mut s.volume, &mut s.pan),
                AutoTarget::Send { send, .. } => {
                    let x = s.sends.iter_mut().find(|x| x.id == send);
                    x.ok_or_else(gone)?.level = v * 1.25;
                }
                AutoTarget::Effect { effect, param, .. } => {
                    let e = s.effects.iter_mut().find(|e| e.id == effect);
                    let at = usize::try_from(param).map_err(|_| gone())?;
                    let q = e.and_then(|e| e.params.get_mut(at)).ok_or_else(gone)?;
                    *q = v;
                }
            }
            Ok(())
        }),
    }
}

/// The track that automation clips stand on in Studio Mode: a pattern track that already holds one, else a new one at the end.
fn home_track(p: &mut Project) -> i64 {
    let on = |t: &Track| {
        let mine = |c: &Clip| c.kind == ClipKind::Automation && c.track_id == t.id;
        t.kind == TrackKind::Pattern
            && (t.name == TRACK_NAME || p.clips.iter().any(mine))
            && !t.studio_hidden
    };
    if let Some(t) = p.tracks.iter().find(|t| on(t)) {
        return t.id;
    }
    let id = p.tracks.iter().map(|t| t.id).max().unwrap_or(0).max(0) + 1;
    let mut t = Track::new(id, TRACK_NAME, TrackKind::Pattern);
    t.colour = 0xffa7_8bff;
    let master = p.tracks.iter().position(|t| t.kind == TrackKind::Master);
    p.tracks.insert(master.unwrap_or(p.tracks.len()), t);
    id
}

/// The first lane from `from` on that is free between two beats.
fn free_lane(p: &Project, from: i64, start: f64, end: f64) -> i64 {
    let map = lanes::compute_lanes(p);
    let busy: Vec<i64> = p
        .clips
        .iter()
        .filter(|c| c.start < end && c.start + c.length > start)
        .map(|c| lanes::clip_lane_with(p, &map, c))
        .collect();
    (from.max(1)..)
        .find(|l| !busy.contains(l))
        .unwrap_or(from.max(1))
}

/// A new automation clip for control `t`. Without `points` it holds the value the control has now. `place` is the track and the lane
/// it goes to (0 = choose: a track for automation, a free lane). Returns its id.
pub fn add(
    p: &mut Project,
    t: AutoTarget,
    name: &str,
    (start, length): (f64, f64),
    points: Option<Vec<AutoPoint>>,
    place: (i64, i64),
) -> Result<ClipId, String> {
    if fx::lane_points(p, t).is_none() {
        return Err("The control to automate does not exist.".into());
    }
    if !(start.is_finite() && start >= 0.0 && length.is_finite() && length > 0.0) {
        return Err("An automation clip needs a place in the song and a length.".into());
    }
    let points = points.unwrap_or_else(|| {
        vec![AutoPoint {
            beat: 0.0,
            value: rest_value(p, t).unwrap_or(0.5),
            curve: Some(Curve::Linear),
        }]
    });
    check(&points)?;
    match (place.0, p.track(place.0)) {
        (0, _) => {}
        (_, Some(t)) if t.kind == TrackKind::Pattern => {}
        _ => return Err("Automation clips go on a pattern track.".into()),
    }
    let track = match place.0 {
        0 => home_track(p),
        t => t,
    };
    let id = p.clips.iter().map(|c| c.id).max().unwrap_or(0).max(0) + 1;
    let mut c = Clip::new_audio(id, track, "", start, length);
    c.kind = ClipKind::Automation;
    c.name = name.to_string();
    c.beat_lab_lane = match place.1 {
        0 => free_lane(p, 1, start, start + length),
        l => l,
    };
    write_target(&mut c.raw, TARGET, t);
    c.raw.set(POINTS, fx::curve_value(&points));
    p.clips.push(c);
    Ok(ClipId::new(id))
}

/// Replaces the curve of automation clip `clip`.
pub fn set_points(p: &mut Project, clip: ClipId, points: Vec<AutoPoint>) -> Result<(), String> {
    check(&points)?;
    let c = p
        .clips
        .iter_mut()
        .find(|c| c.id == clip.get() && c.kind == ClipKind::Automation)
        .ok_or_else(|| format!("Clip {clip} is not an automation clip."))?;
    c.raw.set(POINTS, fx::curve_value(&points));
    Ok(())
}

/// Points an automation clip at another control.
pub fn set_target(p: &mut Project, clip: ClipId, t: AutoTarget, name: &str) -> Result<(), String> {
    if fx::lane_points(p, t).is_none() {
        return Err("The control to automate does not exist.".into());
    }
    let c = p
        .clips
        .iter_mut()
        .find(|c| c.id == clip.get() && c.kind == ClipKind::Automation)
        .ok_or_else(|| format!("Clip {clip} is not an automation clip."))?;
    write_target(&mut c.raw, TARGET, t);
    c.name = name.to_string();
    Ok(())
}

/// The value of a curve at `beat` (the first value before it, the last one after it). `None` without points.
pub fn value_at(points: &[AutoPoint], beat: f64) -> Option<f64> {
    let (first, last) = (points.first()?, points.last()?);
    if beat <= first.beat {
        return Some(first.value);
    }
    if beat >= last.beat {
        return Some(last.value);
    }
    let i = points.partition_point(|p| p.beat <= beat);
    let (a, b) = (points[i - 1], points[i]);
    let t = (beat - a.beat) / (b.beat - a.beat).max(1e-12);
    let t = match a.curve {
        Some(Curve::Hold) => 0.0,
        Some(Curve::Smooth) => t * t * (3.0 - 2.0 * t),
        _ => t,
    };
    Some(a.value + (b.value - a.value) * t)
}

/// The part of a curve between two beats, with a point on both. A smooth piece that is cut becomes short straight ones.
pub fn slice(points: &[AutoPoint], from: f64, to: f64) -> Vec<AutoPoint> {
    const PIECES: usize = 16;
    let at = |beat: f64, curve: Option<Curve>| {
        value_at(points, beat).map(|value| AutoPoint { beat, value, curve })
    };
    let shape = |beat: f64| {
        let i = points.partition_point(|p| p.beat <= beat);
        i.checked_sub(1).and_then(|i| points[i].curve)
    };
    let mut out: Vec<AutoPoint> = Vec::new();
    let inside = points.iter().filter(|p| p.beat > from && p.beat < to);
    let mut stops: Vec<f64> = vec![from];
    stops.extend(inside.map(|p| p.beat));
    stops.push(to);
    for w in stops.windows(2) {
        let (a, b) = (w[0], w[1]);
        let i = points.partition_point(|p| p.beat <= a);
        let cut = i > 0
            && points[i - 1].curve == Some(Curve::Smooth)
            && points
                .get(i)
                .is_some_and(|n| points[i - 1].beat != a || n.beat != b);
        if cut {
            out.extend((0..PIECES).filter_map(|k| {
                let beat = a + (b - a) * k as f64 / PIECES as f64;
                at(beat, Some(Curve::Linear))
            }));
        } else {
            out.extend(at(a, shape(a)));
        }
    }
    out.extend(at(to, Some(Curve::Hold)));
    out
}

/// True when the clip's track or lane is not muted. Solo is about sound: it never switches automation off.
fn plays(p: &Project, c: &Clip) -> bool {
    if p.track(c.track_id).is_some_and(|t| t.mute) {
        return false;
    }
    let lane = lanes::clip_lane(p, c);
    let muted = |l: &crate::LaneInfo| l.lane == lane && l.mute && !l.solo;
    p.lanes_bypassed || !p.beat_lab_lanes.iter().any(muted)
}

/// The curve a control follows: its clips, and between them its lane or the value the last clip left.
fn merged(lane: &[AutoPoint], rest: Option<f64>, clips: &[&Clip]) -> Vec<AutoPoint> {
    let mut order: Vec<&Clip> = clips.to_vec();
    order.sort_by(|a, b| a.start.total_cmp(&b.start)); // stable: of two that start together the later in the list wins
    let mut out: Vec<AutoPoint> = Vec::new();
    let mut put = |v: Vec<AutoPoint>, shift: f64| {
        let n = v.len();
        for (k, mut p) in v.into_iter().enumerate() {
            p.beat = (p.beat + shift).max(out.last().map_or(0.0, |l| l.beat + JUMP));
            p.curve = Some(match p.curve {
                _ if k + 1 == n => Curve::Hold, // what follows starts with a jump
                c => c.unwrap_or(Curve::Linear),
            });
            out.push(p);
        }
    };
    let mut at = 0.0;
    for (i, c) in order.iter().enumerate() {
        let points = points_of(c);
        let next = order.get(i + 1).map_or(f64::INFINITY, |n| n.start);
        let end = (c.start + c.length).min(next);
        if end <= c.start || points.is_empty() {
            continue;
        }
        if !lane.is_empty() {
            if c.start > at {
                put(slice(lane, at, c.start), 0.0);
            }
        } else if at == 0.0 && c.start > 0.0 {
            let value = rest.unwrap_or(points[0].value);
            let beat = 0.0;
            put(
                vec![AutoPoint {
                    beat,
                    value,
                    curve: None,
                }],
                0.0,
            );
        }
        let off = offset_of(c);
        put(slice(&points, off, off + (end - c.start)), c.start - off);
        at = end;
    }
    if let Some(last) = lane.last().filter(|_| at > 0.0) {
        put(slice(lane, at, last.beat.max(at)), 0.0);
    }
    out
}

/// The project as the engine plays it: what the automation clips do, written into the lanes of the controls they drive. `None` when
/// there is no automation clip. The clips stay in the copy (they count for the length of the song and nothing plays them).
pub fn resolve(p: &Project) -> Option<Project> {
    let mut by: Vec<(AutoTarget, Vec<&Clip>)> = Vec::new();
    for c in &p.clips {
        let Some(t) = target_of(c).filter(|_| plays(p, c)) else {
            continue;
        };
        let t = with_channel(t, strip::resolve(p, t.channel()));
        match by.iter_mut().find(|(x, _)| *x == t) {
            Some((_, v)) => v.push(c),
            None => by.push((t, vec![c])),
        }
    }
    if by.is_empty() {
        return None;
    }
    let mut out = p.clone();
    for (t, clips) in by {
        // a clip whose control was deleted does nothing
        if let Some(lane) = fx::lane_full(p, t) {
            let points = merged(&lane, rest_value(p, t), &clips);
            let _ = fx::set_automation(&mut out, t, points);
        }
    }
    Some(out)
}

fn with_channel(t: AutoTarget, channel: ChannelRef) -> AutoTarget {
    match t {
        AutoTarget::Volume(_) => AutoTarget::Volume(channel),
        AutoTarget::Pan(_) => AutoTarget::Pan(channel),
        AutoTarget::Send { send, .. } => AutoTarget::Send { channel, send },
        AutoTarget::Effect { effect, param, .. } => AutoTarget::Effect {
            channel,
            effect,
            param,
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Effect, EffectKind};

    fn pt(beat: f64, value: f64, curve: Curve) -> AutoPoint {
        AutoPoint {
            beat,
            value,
            curve: Some(curve),
        }
    }

    fn project() -> Project {
        let mut p = Project::new("a", "A");
        p.tracks.push(Track::new(1, "T", TrackKind::Audio));
        p.tracks.push(Track::new(9, "Master", TrackKind::Master));
        let id = fx::next_effect_id(&p);
        strip::edit(&mut p, ChannelRef::Insert(3), |t| {
            t.effects
                .push(Effect::new(id, EffectKind::Reverb, vec![0.2, 0.3, 0.4]));
            Ok(())
        })
        .unwrap();
        p
    }

    const VOLUME: AutoTarget = AutoTarget::Volume(ChannelRef::TrackStrip(1));
    const KNOB: AutoTarget = AutoTarget::Effect {
        channel: ChannelRef::Insert(3),
        effect: 1,
        param: 1,
    };

    fn ramp() -> Option<Vec<AutoPoint>> {
        Some(vec![
            pt(0.0, 0.0, Curve::Linear),
            pt(4.0, 1.0, Curve::Linear),
        ])
    }

    /// What a control plays at `beat` in the resolved project.
    fn heard(p: &Project, t: AutoTarget, beat: f64) -> f64 {
        let r = resolve(p).expect("clips");
        value_at(&fx::lane_full(&r, t).unwrap(), beat).unwrap()
    }

    #[test]
    fn a_clip_drives_its_control_and_leaves_its_last_value() {
        let mut p = project();
        assert!(resolve(&p).is_none());
        let id = add(&mut p, KNOB, "Knob", (4.0, 4.0), ramp(), (0, 0)).unwrap();
        for (beat, want) in [
            (0.0, 0.3),
            (3.9, 0.3),
            (4.01, 0.0025),
            (6.0, 0.5),
            (8.5, 1.0),
            (99.0, 1.0),
        ] {
            assert!(
                (heard(&p, KNOB, beat) - want).abs() < 1e-3,
                "{beat}: {}",
                heard(&p, KNOB, beat)
            );
        }
        // trimmed on both sides it plays the middle of its curve
        let c = p.clips.iter_mut().find(|c| c.id == id.get()).unwrap();
        c.raw.set(OFFSET, Value::Num(1.0));
        c.length = 2.0;
        assert!((heard(&p, KNOB, 4.001) - 0.25).abs() < 1e-2);
        assert!((heard(&p, KNOB, 20.0) - 0.75).abs() < 1e-6);
        // the project itself has no lane
        assert!(fx::lane_points(&p, KNOB).unwrap().is_empty());
    }

    #[test]
    fn the_lane_plays_where_no_clip_does_and_the_later_clip_takes_over() {
        let mut p = project();
        let lane = vec![pt(0.0, 0.2, Curve::Linear), pt(16.0, 0.6, Curve::Linear)];
        fx::set_automation(&mut p, VOLUME, lane).unwrap();
        add(&mut p, VOLUME, "a", (4.0, 8.0), ramp(), (0, 0)).unwrap();
        let hold = Some(vec![pt(0.0, 0.9, Curve::Hold)]);
        add(&mut p, VOLUME, "b", (6.0, 2.0), hold, (0, 0)).unwrap();
        for (beat, want) in [
            (2.0, 0.25),
            (5.0, 0.25),
            (7.0, 0.9),
            (10.0, 0.45),
            (30.0, 0.6),
        ] {
            let got = heard(&p, VOLUME, beat);
            assert!((got - want).abs() < 1e-3, "{beat}: {got}");
        }
        // each clip has its own legacy lane, both stand on one Studio track
        let on: Vec<_> = p
            .clips
            .iter()
            .map(|c| (c.track_id, c.beat_lab_lane))
            .collect();
        assert_eq!(on[0].0, on[1].0);
        assert_ne!(on[0].1, on[1].1);
        assert_eq!(p.tracks.last().unwrap().kind, TrackKind::Master);
    }

    #[test]
    fn a_control_is_moved_to_the_value_it_then_rests_at() {
        let mut p = project();
        for t in [
            VOLUME,
            KNOB,
            AutoTarget::Pan(ChannelRef::TrackStrip(1)),
            AutoTarget::Volume(ChannelRef::Insert(7)),
        ] {
            set_control(&mut p, t, 0.25).unwrap();
            assert!((rest_value(&p, t).unwrap() - 0.25).abs() < 1e-9, "{t:?}");
        }
        let before = p.clone();
        let gone = AutoTarget::Volume(ChannelRef::TrackStrip(77));
        assert!(set_control(&mut p, gone, 0.5).is_err());
        assert!(set_control(&mut p, KNOB, f64::NAN).is_err());
        assert_eq!(p, before);
    }

    #[test]
    fn mute_switches_a_clip_off_and_a_missing_control_is_left_alone() {
        let mut p = project();
        add(&mut p, KNOB, "k", (0.0, 4.0), ramp(), (0, 0)).unwrap();
        let track = p.clips[0].track_id;
        p.track_mut(track).unwrap().mute = true;
        assert!(resolve(&p).is_none());
        p.track_mut(track).unwrap().mute = false;
        fx::remove_effect(&mut p, ChannelRef::Insert(3), 1).unwrap();
        assert!(resolve(&p).is_some_and(|r| r.insert_channels.is_empty()));
        assert!(add(&mut p, KNOB, "k", (0.0, 4.0), None, (0, 0)).is_err());
        assert!(add(&mut p, VOLUME, "k", (0.0, 0.0), None, (0, 0)).is_err());
        assert!(add(&mut p, VOLUME, "k", (0.0, 1.0), None, (1, 0)).is_err());
        assert!(set_points(&mut p, ClipId::new(1), vec![]).is_err());
    }

    #[test]
    fn a_target_survives_a_save_and_a_cut_smooth_curve_keeps_its_shape() {
        for t in [
            VOLUME,
            KNOB,
            AutoTarget::Pan(ChannelRef::Insert(7)),
            AutoTarget::Send {
                channel: ChannelRef::TrackStrip(2),
                send: 5,
            },
        ] {
            assert_eq!(read_target(&target_value(t)), Some(t));
        }
        let curve = [pt(0.0, 0.0, Curve::Smooth), pt(8.0, 1.0, Curve::Linear)];
        let part = slice(&curve, 2.0, 5.0);
        for k in 0..=30 {
            let b = 2.0 + f64::from(k) * 0.1;
            let d = value_at(&part, b).unwrap() - value_at(&curve, b).unwrap();
            assert!(d.abs() < 2e-3, "{b}: {d}");
        }
    }
}
