//! MIDI learn (ADR-0028): which knob of a hardware controller moves which control of the project. A control has at most one knob; one
//! knob may move several controls.
//!
//! Stored in the optional root key `midiControls`: `[{cc, channel, target}]` with the channel 1..16 and the target written as an
//! automation clip writes it ([`crate::autoclip::write_target`]). Older versions keep the key. An entry whose control was deleted
//! does nothing.

use crate::autoclip::{read_target, write_target};
use crate::fx::{self, AutoTarget};
use crate::raw::get_i64;
use crate::Project;
use yamaar_core::{Obj, Value};

const KEY: &str = "midiControls";
const TARGET: &str = "target";

/// A controller number on a MIDI channel.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Knob {
    /// 1..=16.
    pub channel: u8,
    pub cc: u8,
}

/// Controllers that mean something fixed: the data entry and channel mode messages.
pub fn can_learn(cc: u8) -> bool {
    !(matches!(cc, 6 | 38 | 96..=101) || cc >= 120)
}

fn from_value(v: &Value) -> Option<(Knob, AutoTarget)> {
    let o = v.as_obj()?;
    let (channel, cc) = (get_i64(o, "channel", 0), get_i64(o, "cc", -1));
    ((1..=16).contains(&channel) && (0..120).contains(&cc)).then_some(())?;
    let knob = Knob {
        channel: channel as u8,
        cc: cc as u8,
    };
    Some((knob, read_target(o.get(TARGET)?)?))
}

pub fn all(p: &Project) -> Vec<(Knob, AutoTarget)> {
    match p.raw.get(KEY) {
        Some(Value::Arr(a)) => a.iter().filter_map(from_value).collect(),
        _ => Vec::new(),
    }
}

/// The knob that moves control `t`.
pub fn knob_of(p: &Project, t: AutoTarget) -> Option<Knob> {
    all(p).into_iter().find(|(_, x)| *x == t).map(|(k, _)| k)
}

/// Lets `knob` move control `t`, in place of the knob it had.
pub fn learn(p: &mut Project, t: AutoTarget, knob: Knob) -> Result<(), String> {
    if fx::lane_points(p, t).is_none() {
        return Err("The control does not exist any more.".into());
    }
    if !(1..=16).contains(&knob.channel) || !can_learn(knob.cc) {
        return Err(format!(
            "Controller {} cannot be used for this. Move another knob.",
            knob.cc
        ));
    }
    let mut list = match p.raw.get(KEY) {
        Some(Value::Arr(a)) => a.clone(),
        _ => Vec::new(),
    };
    list.retain(|v| from_value(v).is_none_or(|(_, x)| x != t));
    let mut o = Obj::new();
    o.set("cc", Value::Num(f64::from(knob.cc)));
    o.set("channel", Value::Num(f64::from(knob.channel)));
    write_target(&mut o, TARGET, t);
    list.push(Value::Obj(o));
    p.raw.set(KEY, Value::Arr(list));
    Ok(())
}

pub fn forget(p: &mut Project, t: AutoTarget) -> Result<(), String> {
    let missing = || Err("No knob moves this control.".to_string());
    let Some(Value::Arr(a)) = p.raw.get_mut(KEY) else {
        return missing();
    };
    let n = a.len();
    a.retain(|v| from_value(v).is_none_or(|(_, x)| x != t));
    if a.len() == n {
        return missing();
    }
    if a.is_empty() {
        p.raw.remove(KEY);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::routing::ChannelRef;
    use crate::{Track, TrackKind};

    #[test]
    fn a_control_has_one_knob_and_a_knob_may_have_many_controls() {
        let mut p = Project::new("m", "M");
        p.tracks.push(Track::new(1, "T", TrackKind::Audio));
        let clean = p.clone();
        let volume = AutoTarget::Volume(ChannelRef::TrackStrip(1));
        let pan = AutoTarget::Pan(ChannelRef::Insert(4));
        let knob = |channel, cc| Knob { channel, cc };
        learn(&mut p, volume, knob(1, 7)).unwrap();
        learn(&mut p, volume, knob(2, 20)).unwrap();
        learn(&mut p, pan, knob(2, 20)).unwrap();
        assert_eq!(all(&p), [(knob(2, 20), volume), (knob(2, 20), pan)]);
        let back = Project::from_value(&p.to_value()).unwrap();
        assert_eq!(knob_of(&back, pan), Some(knob(2, 20)));
        let before = p.clone();
        let gone = AutoTarget::Volume(ChannelRef::TrackStrip(9));
        assert!(learn(&mut p, gone, knob(1, 7)).is_err());
        assert!(
            learn(&mut p, pan, knob(1, 123)).is_err() && learn(&mut p, pan, knob(0, 7)).is_err()
        );
        assert_eq!(p, before);
        forget(&mut p, volume).unwrap();
        assert!(forget(&mut p, volume).is_err());
        forget(&mut p, pan).unwrap();
        assert_eq!(p, clean);
    }
}
