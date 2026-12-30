//! One address for every mixer channel (ADR-0020): the strip of a track, or a Mixer Insert. Effects, sends and automation are
//! edited through this module.
//!
//! The record of an Insert is sparse: it is made by the first edit that needs it and goes away again when nothing is left in it.

use crate::inserts::{self, mapped_track_of_insert, InsertRec, MAX_INSERT};
use crate::routing::ChannelRef;
use crate::{Project, Track, TrackKind};

impl ChannelRef {
    fn missing(self) -> String {
        match self {
            ChannelRef::TrackStrip(t) => format!("Track {t} does not exist."),
            ChannelRef::Insert(n) => format!("Insert {n} is out of range."),
        }
    }
}

/// The channel an address really means: an Insert that a track carries (a project saved before ADR-0020) is that track's strip.
pub fn resolve(p: &Project, ch: ChannelRef) -> ChannelRef {
    match ch {
        ChannelRef::Insert(n) => mapped_track_of_insert(p, n).map_or(ch, ChannelRef::TrackStrip),
        ChannelRef::TrackStrip(_) => ch,
    }
}

/// The record of a channel. `None`: no such track, or an Insert that holds no effect, send or automation.
pub fn strip(p: &Project, ch: ChannelRef) -> Option<&Track> {
    match resolve(p, ch) {
        ChannelRef::TrackStrip(t) => p.track(t),
        ChannelRef::Insert(n) => p.insert_channels.iter().find(|c| c.id == n),
    }
}

/// True when the address names a channel: a track of the project, or an Insert number in range (a fixed Insert always exists).
pub fn exists(p: &Project, ch: ChannelRef) -> bool {
    match resolve(p, ch) {
        ChannelRef::TrackStrip(t) => p.track(t).is_some(),
        ChannelRef::Insert(n) => (1..=MAX_INSERT).contains(&n),
    }
}

/// Edits the record of a channel, all or nothing: when `f` refuses, the project is as it was.
pub fn edit<R>(
    p: &mut Project,
    ch: ChannelRef,
    f: impl FnOnce(&mut Track) -> Result<R, String>,
) -> Result<R, String> {
    if !exists(p, ch) {
        return Err(ch.missing());
    }
    let n = match resolve(p, ch) {
        ChannelRef::TrackStrip(t) => {
            return f(p.track_mut(t).ok_or_else(|| ch.missing())?);
        }
        ChannelRef::Insert(n) => n,
    };
    let at = p.insert_channels.iter().position(|c| c.id == n);
    let mut t = match at {
        Some(i) => p.insert_channels[i].clone(),
        None => new_insert_record(p, n),
    };
    let r = f(&mut t)?;
    match at {
        Some(i) => p.insert_channels[i] = t,
        None => {
            // the channel record carries the fader, pan, Mute and Solo from now on
            p.inserts.retain(|r| r.index != n);
            p.insert_channels.push(t);
            p.insert_channels.sort_by_key(|c| c.id);
        }
    }
    prune_insert(p, n);
    Ok(r)
}

/// A channel record for Insert `n` with the fader, pan, Mute and Solo it has now.
fn new_insert_record(p: &Project, n: i64) -> Track {
    let s = inserts::insert_settings(p, n);
    let mut t = Track::new(n, &format!("Insert {n}"), TrackKind::Audio);
    t.volume = s.volume;
    t.pan = s.pan;
    t.mute = s.mute;
    t.solo = s.solo;
    t
}

/// Drops the channel record of Insert `n` when it holds nothing of its own (no effect, send, automation or chain bypass). Its
/// fader, pan, Mute and Solo stay, as a plain record, unless they are the defaults.
pub fn prune_insert(p: &mut Project, n: i64) {
    let Some(i) = p.insert_channels.iter().position(|c| c.id == n) else {
        return;
    };
    let c = &p.insert_channels[i];
    let bypass = crate::raw::get_bool(&c.raw, "chainBypass", false);
    if c.effects.is_empty() && c.sends.is_empty() && !bypass && !inserts::has_automation(c) {
        let s = inserts::insert_settings(p, n);
        p.insert_channels.remove(i);
        if !s.is_default() {
            p.inserts.retain(|r| r.index != n);
            p.inserts.push(InsertRec::new(n, s));
            p.inserts.sort_by_key(|r| r.index);
        }
    }
}

/// Every channel with a record, in mixer order: the tracks, then the Inserts by number.
pub fn all(p: &Project) -> impl Iterator<Item = &Track> {
    p.tracks.iter().chain(p.insert_channels.iter())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Effect, EffectKind};

    fn project() -> Project {
        let mut p = Project::new("s", "S");
        p.tracks.push(Track::new(1, "A", TrackKind::Audio));
        p
    }

    #[test]
    fn an_insert_record_is_made_by_the_first_edit_and_goes_with_the_last() {
        let mut p = project();
        inserts::set_insert_settings(
            &mut p,
            5,
            inserts::InsertSettings {
                volume: 0.5,
                ..Default::default()
            },
        )
        .unwrap();
        let before = p.clone();
        let five = ChannelRef::Insert(5);
        assert!(exists(&p, five) && strip(&p, five).is_none());
        edit(&mut p, five, |t| {
            t.effects.push(Effect::new(1, EffectKind::Reverb, vec![]));
            Ok(())
        })
        .unwrap();
        assert_eq!(strip(&p, five).unwrap().volume, 0.5);
        assert!(p.inserts.is_empty(), "one record for one channel");
        edit(&mut p, five, |t| {
            t.effects.clear();
            Ok(())
        })
        .unwrap();
        assert_eq!(p, before, "the plain record is back");
    }

    #[test]
    fn a_refused_edit_and_a_bad_address_change_nothing() {
        let mut p = project();
        let before = p.clone();
        for ch in [
            ChannelRef::Insert(5),
            ChannelRef::Insert(0),
            ChannelRef::Insert(MAX_INSERT + 1),
            ChannelRef::TrackStrip(77),
        ] {
            let r: Result<(), String> = edit(&mut p, ch, |_| Err("no".into()));
            assert!(r.is_err());
            assert_eq!(p, before);
        }
    }

    #[test]
    fn an_insert_an_older_project_mapped_is_the_tracks_strip() {
        let mut p = project();
        p.tracks[0].insert_number = 3;
        edit(&mut p, ChannelRef::Insert(3), |t| {
            t.volume = 0.25;
            Ok(())
        })
        .unwrap();
        assert_eq!(p.tracks[0].volume, 0.25);
        assert!(p.insert_channels.is_empty());
    }
}
