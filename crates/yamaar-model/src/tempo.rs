//! The tempo track (ADR-0026): tempo changes inside a song. The project's own tempo (`settings.bpm`) is the tempo at the start; from
//! a change on, its tempo is in force until the next one. Bars and beats stay the unit of everything on the timeline.
//!
//! Stored in the optional root key `tempoChanges`, a list of `{beat, bpm}`. Older versions keep the key and play the song at its
//! first tempo; a project without a change does not have the key. An entry this version cannot read is kept.
//!
//! [`Clock`] is the one place that turns beats into time. The engine works with one constant tempo inside: [`Clock::flatten`] gives
//! it a copy of the project whose beats are stretched so that everything falls on its right moment at that tempo.

use crate::autoclip;
use crate::fx::{self, AutoPoint, Curve};
use crate::raw::get_f64;
use crate::{Clip, ClipKind, Project, Track};
use yamaar_core::time::{TempoMap, TempoPoint};
use yamaar_core::{Obj, Value};

const KEY: &str = "tempoChanges";
/// The tempos a project accepts (the validator's range).
pub const RANGE: std::ops::RangeInclusive<f64> = 20.0..=300.0;
const NEAR: f64 = 1e-6;

fn from_value(v: &Value) -> Option<TempoPoint> {
    let o = v.as_obj()?;
    let (beat, bpm) = (get_f64(o, "beat", -1.0), get_f64(o, "bpm", 0.0));
    (beat.is_finite() && beat > 0.0 && RANGE.contains(&bpm)).then_some(TempoPoint { beat, bpm })
}

/// The tempo changes after the start of the song, in order.
pub fn changes(p: &Project) -> Vec<TempoPoint> {
    let mut v: Vec<TempoPoint> = match p.raw.get(KEY) {
        Some(Value::Arr(a)) => a.iter().filter_map(from_value).collect(),
        _ => Vec::new(),
    };
    v.sort_by(|a, b| a.beat.total_cmp(&b.beat));
    v
}

fn check(beat: f64, bpm: f64) -> Result<f64, String> {
    if !(beat.is_finite() && beat > NEAR) {
        return Err(
            "The tempo at the start of the song is the project tempo; a change stands later."
                .into(),
        );
    }
    if !RANGE.contains(&bpm) {
        return Err(format!(
            "A tempo is from {} to {} BPM.",
            RANGE.start(),
            RANGE.end()
        ));
    }
    Ok((bpm * 100.0).round() / 100.0)
}

fn is_at(v: &Value, beat: f64) -> bool {
    from_value(v).is_some_and(|t| (t.beat - beat).abs() < NEAR)
}

/// Sets the tempo from `beat` on: a new change, or a new tempo for the change that stands there.
pub fn set(p: &mut Project, beat: f64, bpm: f64) -> Result<(), String> {
    let bpm = check(beat, bpm)?;
    let mut list = match p.raw.get(KEY) {
        Some(Value::Arr(a)) => a.clone(),
        _ => Vec::new(),
    };
    match list.iter_mut().find(|v| is_at(v, beat)) {
        Some(Value::Obj(o)) => o.set("bpm", Value::Num(bpm)),
        _ => {
            let mut o = Obj::new();
            o.set("beat", Value::Num(beat));
            o.set("bpm", Value::Num(bpm));
            list.push(Value::Obj(o));
        }
    }
    p.raw.set(KEY, Value::Arr(list));
    Ok(())
}

/// Moves the change at `from` to `to`. Two changes never share a place.
pub fn move_to(p: &mut Project, from: f64, to: f64) -> Result<(), String> {
    check(to, *RANGE.start())?;
    if (from - to).abs() >= NEAR && changes(p).iter().any(|t| (t.beat - to).abs() < NEAR) {
        return Err("There is already a tempo change here.".into());
    }
    let entry = match p.raw.get_mut(KEY) {
        Some(Value::Arr(a)) => a.iter_mut().find(|v| is_at(v, from)),
        _ => None,
    };
    match entry {
        Some(Value::Obj(o)) => {
            o.set("beat", Value::Num(to));
            Ok(())
        }
        _ => Err("There is no tempo change there.".into()),
    }
}

pub fn delete(p: &mut Project, beat: f64) -> Result<(), String> {
    let missing = || Err("There is no tempo change there.".to_string());
    let Some(Value::Arr(a)) = p.raw.get_mut(KEY) else {
        return missing();
    };
    let n = a.len();
    a.retain(|v| !is_at(v, beat));
    if a.len() == n {
        return missing();
    }
    if a.is_empty() {
        p.raw.remove(KEY);
    }
    Ok(())
}

/// Takes every tempo change away (the audition of a pattern plays at one tempo).
pub fn clear(p: &mut Project) {
    p.raw.remove(KEY);
}

/// Turns beats into time and back for one project. With one tempo it calculates exactly what the engine always did.
#[derive(Clone, Debug, PartialEq)]
pub struct Clock {
    /// The tempo at the start of the song.
    bpm: f64,
    map: Option<TempoMap>,
}

impl Clock {
    pub fn constant(bpm: f64) -> Clock {
        Clock { bpm, map: None }
    }

    pub fn of(p: &Project) -> Clock {
        let bpm = p.settings.bpm;
        let bpm = if bpm.is_finite() { bpm.max(1.0) } else { 120.0 };
        Clock::new(bpm, &changes(p))
    }

    pub fn new(bpm: f64, changes: &[TempoPoint]) -> Clock {
        if changes.is_empty() {
            return Clock::constant(bpm);
        }
        let mut points = vec![TempoPoint { beat: 0.0, bpm }];
        points.extend_from_slice(changes);
        Clock {
            bpm,
            map: Some(TempoMap::new(&points)),
        }
    }

    /// False when the whole song has one tempo.
    pub fn changes(&self) -> bool {
        self.map.is_some()
    }

    /// The tempo at the start.
    pub fn base(&self) -> f64 {
        self.bpm
    }

    pub fn bpm_at(&self, beat: f64) -> f64 {
        self.map.as_ref().map_or(self.bpm, |m| m.bpm_at(beat))
    }

    /// Seconds from the start of the song to `beat` (a beat before the start counts at the first tempo).
    pub fn seconds(&self, beat: f64) -> f64 {
        match &self.map {
            Some(m) if beat > 0.0 => m.seconds_at(beat),
            _ => beat * 60.0 / self.bpm,
        }
    }

    pub fn beat(&self, seconds: f64) -> f64 {
        match &self.map {
            Some(m) if seconds > 0.0 => m.beat_at(seconds),
            _ => seconds * self.bpm / 60.0,
        }
    }

    pub fn frames(&self, beat: f64, rate: f64) -> i64 {
        (self.seconds(beat) * rate).round() as i64
    }

    /// The beat that stands at the moment of `beat` when the whole song runs at the first tempo.
    pub fn flat(&self, beat: f64) -> f64 {
        match &self.map {
            Some(_) => self.seconds(beat) * self.bpm / 60.0,
            None => beat,
        }
    }

    /// The inverse of [`Clock::flat`].
    pub fn unflat(&self, flat: f64) -> f64 {
        match &self.map {
            Some(_) => self.beat(flat * 60.0 / self.bpm),
            None => flat,
        }
    }

    /// The length at the first tempo of the piece of the song from `start` that is `length` beats long.
    pub fn flat_length(&self, start: f64, length: f64) -> f64 {
        match &self.map {
            Some(_) => self.flat(start + length) - self.flat(start),
            None => length,
        }
    }

    /// The tempo changes as they are used (empty with one tempo).
    pub fn points(&self) -> &[TempoPoint] {
        self.map.as_ref().map_or(&[], TempoMap::points)
    }

    /// The project with every beat moved to where it stands at the first tempo, so that a player with one tempo plays it right.
    /// Pattern clips are left alone: their steps follow the pattern, which many clips share. `None` with one tempo.
    pub fn flatten(&self, p: &Project) -> Option<Project> {
        self.map.as_ref()?;
        let mut out = p.clone();
        for c in &mut out.clips {
            if !matches!(c.kind, ClipKind::Pattern | ClipKind::Automation) {
                self.flatten_clip(c);
            }
        }
        for t in out.tracks.iter_mut().chain(&mut out.insert_channels) {
            self.flatten_lanes(t);
        }
        Some(out)
    }

    fn flatten_clip(&self, c: &mut Clip) {
        let (start, zero) = (c.start, self.flat(c.start));
        let at = |beat: f64| self.flat(start + beat) - zero;
        for n in &mut c.notes {
            let end = at(n.start + n.length);
            n.start = at(n.start);
            n.length = end - n.start;
        }
        for e in &mut c.controls {
            e.beat = at(e.beat);
        }
        for e in &mut c.programs {
            e.beat = at(e.beat);
        }
        if audio_follows_tempo(c) {
            // the skipped start of a clip that follows the tempo is a number of beats
            let trimmed = c.source_offset_seconds * self.bpm / 60.0;
            c.source_offset_seconds = self.seconds(start) - self.seconds(start - trimmed);
        }
        c.length = at(c.length);
        c.start = zero;
    }

    fn flatten_curve(&self, v: Option<&mut Value>) {
        let Some(v) = v else { return };
        let points = fx::read_curve(Some(v));
        let (Some(first), Some(last)) = (points.first(), points.last()) else {
            return;
        };
        // a line that runs across a change of tempo has a bend there
        let mut stops = vec![first.beat];
        let inside = |b: f64| b > first.beat && b < last.beat;
        stops.extend(self.points().iter().map(|t| t.beat).filter(|b| inside(*b)));
        stops.push(last.beat);
        let mut out: Vec<AutoPoint> = Vec::new();
        for w in stops.windows(2) {
            let mut piece = autoclip::slice(&points, w[0], w[1]);
            if w[1] < last.beat {
                piece.pop(); // the next piece starts with it
            }
            out.extend(piece);
        }
        if out.is_empty() {
            out = points;
        }
        if let Some(p) = out.last_mut() {
            p.curve = Some(Curve::Hold);
        }
        for p in &mut out {
            p.beat = self.flat(p.beat);
        }
        *v = fx::curve_value(&out);
    }

    fn flatten_lanes(&self, t: &mut Track) {
        self.flatten_curve(t.raw.get_mut("automation"));
        self.flatten_curve(t.raw.get_mut("panAutomation"));
        for s in &mut t.sends {
            self.flatten_curve(s.raw.get_mut("automation"));
        }
        for e in &mut t.effects {
            if let Some(Value::Arr(lanes)) = e.raw.get_mut("automation") {
                for l in lanes {
                    if let Value::Obj(o) = l {
                        self.flatten_curve(o.get_mut("points"));
                    }
                }
            }
        }
    }
}

/// Moves the left edge of a clip to `start`; the audio that stays keeps its place in the song.
pub fn trim_start(c: &mut Clip, clock: &Clock, start: f64) {
    let seconds = if audio_follows_tempo(c) {
        (start - c.start) * 60.0 / clock.base()
    } else {
        clock.seconds(start) - clock.seconds(c.start)
    };
    c.source_offset_seconds += seconds;
    c.length -= start - c.start;
    c.start = start;
}

/// An audio clip that is stretched to the tempo of the project.
pub fn audio_follows_tempo(c: &Clip) -> bool {
    let edit = c.raw.get("audioEdit").and_then(Value::as_obj);
    c.kind == ClipKind::Audio
        && edit.is_some_and(|e| {
            crate::raw::get_bool(e, "tempoSync", false) && get_f64(e, "sourceBpm", 0.0) > 0.0
        })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fx::AutoTarget;
    use crate::routing::ChannelRef;
    use crate::TrackKind;

    /// 120 BPM, from beat 4 on 60 BPM, from beat 8 on 240 BPM.
    fn project() -> Project {
        let mut p = Project::new("t", "T");
        p.settings.bpm = 120.0;
        p.tracks.push(Track::new(1, "M", TrackKind::Midi));
        set(&mut p, 8.0, 240.0).unwrap();
        set(&mut p, 4.0, 60.0).unwrap();
        p
    }

    #[test]
    fn changes_are_checked_sorted_and_leave_no_trace_when_all_are_gone() {
        let mut p = Project::new("t", "T");
        let clean = p.clone();
        set(&mut p, 8.0, 90.0).unwrap();
        set(&mut p, 4.0, 150.123).unwrap();
        set(&mut p, 8.0, 95.0).unwrap();
        let list = |p: &Project| -> Vec<(f64, f64)> {
            changes(p).iter().map(|t| (t.beat, t.bpm)).collect()
        };
        assert_eq!(list(&p), [(4.0, 150.12), (8.0, 95.0)]);
        let refused = p.clone();
        assert!(set(&mut p, 0.0, 100.0).is_err() && set(&mut p, 2.0, 10.0).is_err());
        assert!(set(&mut p, f64::NAN, 100.0).is_err() && set(&mut p, 2.0, 301.0).is_err());
        assert!(move_to(&mut p, 4.0, 8.0).is_err() && move_to(&mut p, 5.0, 6.0).is_err());
        assert!(delete(&mut p, 5.0).is_err());
        assert_eq!(p, refused);
        move_to(&mut p, 4.0, 12.0).unwrap();
        assert_eq!(list(&p), [(8.0, 95.0), (12.0, 150.12)]);
        delete(&mut p, 8.0).unwrap();
        delete(&mut p, 12.0).unwrap();
        assert_eq!(p, clean);
    }

    #[test]
    fn the_clock_counts_each_piece_at_its_tempo_and_back() {
        let c = Clock::of(&project());
        for (beat, seconds) in [
            (0.0, 0.0),
            (4.0, 2.0),
            (8.0, 6.0),
            (12.0, 7.0),
            (-1.0, -0.5),
        ] {
            assert!((c.seconds(beat) - seconds).abs() < 1e-12, "{beat}");
            assert!((c.beat(seconds) - beat).abs() < 1e-12);
            assert!((c.unflat(c.flat(beat)) - beat).abs() < 1e-9);
        }
        assert_eq!(c.frames(8.0, 48000.0), 288_000);
        assert_eq!((c.bpm_at(3.9), c.bpm_at(4.0)), (120.0, 60.0));
        let one = Clock::constant(120.0);
        assert!(one.flatten(&project()).is_none() && !one.changes());
        assert_eq!(one.flat(3.3), 3.3);
    }

    #[test]
    fn a_flat_project_puts_everything_at_its_moment() {
        let mut p = project();
        let mut c = Clip::new_audio(1, 1, "", 2.0, 8.0);
        c.kind = ClipKind::Midi;
        c.notes = vec![crate::Note {
            id: 1,
            pitch: 60,
            velocity: 0.8,
            start: 1.0,
            length: 2.0,
            raw: Obj::new(),
        }]
        .into();
        p.clips.push(c);
        let volume = AutoTarget::Volume(ChannelRef::TrackStrip(1));
        let point = |beat, value| AutoPoint {
            beat,
            value,
            curve: None,
        };
        fx::set_automation(&mut p, volume, vec![point(0.0, 0.0), point(8.0, 0.8)]).unwrap();
        let clock = Clock::of(&p);
        let f = clock.flatten(&p).unwrap();
        let c = &f.clips[0];
        // beat 2 is at 1 s, beat 10 at 6.5 s; the note runs from beat 3 (1.5 s) to beat 5 (3 s); one flat beat is half a second
        assert_eq!((c.start, c.length), (2.0, 11.0));
        assert_eq!((c.notes[0].start, c.notes[0].length), (1.0, 3.0));
        let lane = fx::lane_full(&f, volume).unwrap();
        for beat in [1.0, 4.0, 5.0, 7.5] {
            let v = autoclip::value_at(&lane, clock.flat(beat)).unwrap();
            assert!((v - beat / 10.0).abs() < 1e-9, "{beat}: {v}");
        }
    }
}
