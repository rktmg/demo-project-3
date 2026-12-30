//! Freeze / Bounce in place: what one track sounds like on its own, before its fader.
//!
//! The original (`AudioEngine::startExport` with `isolateTrackId`, `MockProject::startTrackRender`) renders ONE track: its
//! clips, instrument and inserts and the tracks its compressors listen to (silent, they only feed the key), at fader 0 dB,
//! centre, no sends, straight into a neutral master (0 dB, centre, no master inserts, no automation). The result is a
//! float WAV with the effect tails after the last clip. Here the same rules are applied by building a derived project and
//! handing it to the ordinary offline renderer, so a freeze sounds exactly like the project's own export of that track.

use yamaar_model::{ClipKind, Project, Track, TrackKind};

/// The tracks whose signal the compressors of `track_id` listen to, and their sources in turn (like
/// `MockProject::sidechainSourcesOf`).
pub fn sidechain_sources(p: &Project, track_id: i64) -> Vec<i64> {
    let mut out: Vec<i64> = Vec::new();
    let mut todo = vec![track_id];
    while let Some(at) = todo.pop() {
        let Some(t) = p.tracks.iter().find(|t| t.id == at) else {
            continue;
        };
        for e in &t.effects {
            if e.kind != yamaar_model::EffectKind::Compressor {
                continue;
            }
            let Some(o) = e.raw.get("sidechain").and_then(|v| v.as_obj()) else {
                continue;
            };
            if !o.get("enabled").is_none_or(|v| v.as_bool().unwrap_or(true)) {
                continue;
            }
            let src = o.get("track").map_or(-1.0, |v| v.f64_or(-1.0)) as i64;
            if src >= 0
                && src != track_id
                && !out.contains(&src)
                && p.tracks.iter().any(|x| x.id == src)
            {
                out.push(src);
                todo.push(src);
            }
        }
    }
    out
}

/// The part of the track a render plays: `[start, end)` in beats over its clips with audio (audio tracks, and the
/// rendered clip of a frozen track) or notes (MIDI tracks). `None`: nothing to render.
pub fn render_range(p: &Project, t: &Track) -> Option<(f64, f64)> {
    let mut range: Option<(f64, f64)> = None;
    for c in p.clips.iter().filter(|c| c.track_id == t.id) {
        let sounds = match c.kind {
            ClipKind::Audio => {
                !c.asset_id.is_empty() && p.assets.iter().any(|a| a.id == c.asset_id)
            }
            ClipKind::Midi => !c.notes.is_empty(),
            _ => false,
        };
        if !sounds || c.length <= 0.0 {
            continue;
        }
        let (s, e) = (c.start, c.start + c.length);
        range = Some(match range {
            Some((a, b)) => (a.min(s), b.max(e)),
            None => (s, e),
        });
    }
    range.filter(|(s, e)| e > s)
}

/// What a freeze / bounce can be refused for, checked on the project alone (`MockProject::checkBounce` /
/// `checkFreeze`); the host adds its own conditions (another render running, recording, no engine). `replace_clips`:
/// the "replace clips" bounce.
pub fn check(p: &Project, track_id: i64, freeze: bool, replace_clips: bool) -> Result<(), String> {
    let Some(t) = p.tracks.iter().find(|t| t.id == track_id) else {
        return Err("That track does not exist.".into());
    };
    let what = if freeze { "frozen" } else { "bounced" };
    if !t.can_freeze() {
        return Err(format!("Only audio and MIDI tracks can be {what}."));
    }
    if freeze && t.is_frozen() {
        return Err(format!("'{}' is already frozen.", t.name));
    }
    if replace_clips && t.kind != TrackKind::Audio {
        return Err(format!(
            "Only the clips of an audio track can be replaced. Bounce '{}' to a new track instead.",
            t.name
        ));
    }
    if replace_clips && t.is_frozen() {
        return Err(format!("Unfreeze '{}' first.", t.name));
    }
    if t.armed {
        return Err(format!("Disarm '{}' first.", t.name));
    }
    if render_range(p, t).is_none() {
        return Err(format!(
            "'{}' has nothing to render (no clips with audio, or no notes).",
            t.name
        ));
    }
    Ok(())
}

/// A derived project that sounds like the track alone, before its fader: see the module text. `Err`: the track does not
/// exist or has nothing to render.
pub fn isolated_project(p: &Project, track_id: i64) -> Result<(Project, f64, f64), String> {
    let t = p
        .tracks
        .iter()
        .find(|t| t.id == track_id)
        .ok_or("That track does not exist.")?;
    let (start, end) =
        render_range(p, t).ok_or("The track has nothing to render in this range.")?;
    let keys = sidechain_sources(p, track_id);
    // the automation clips stand on other tracks: what they do to this one goes with it as lanes
    let mut d = yamaar_model::autoclip::resolve(p).unwrap_or_else(|| p.clone());
    d.lanes_bypassed = true; // an isolated track render ignores a legacy lane's Mute / Solo (the original's `onlyTracks`)
    d.tracks
        .retain(|t| t.id == track_id || keys.contains(&t.id) || t.kind == TrackKind::Master);
    d.clips
        .retain(|c| c.track_id == track_id || keys.contains(&c.track_id));
    for t in &mut d.tracks {
        t.parent_id = -1;
        t.sends.clear();
        t.solo = false;
        if t.id == track_id {
            t.mute = false;
            t.volume = 1.0;
            t.pan = 0.0;
        } else if t.kind == TrackKind::Master {
            t.mute = false;
            t.volume = 1.0;
            t.pan = 0.0;
            t.effects.clear();
        } else {
            t.mute = true; // a sidechain source: processed for its key, not heard
        }
        t.raw.remove("automation");
        t.raw.remove("panAutomation");
    }
    Ok((d, start, end))
}

#[cfg(test)]
mod tests {
    use super::*;
    use yamaar_model::{Asset, Clip};

    fn project() -> Project {
        let mut p = Project::new("p", "P");
        let mut a = Track::new(1, "Drums", TrackKind::Audio);
        a.volume = 0.5;
        a.pan = 0.4;
        let mut b = Track::new(2, "Bass", TrackKind::Audio);
        b.mute = true;
        let mut m = Track::new(3, "Master", TrackKind::Master);
        m.volume = 0.25;
        p.tracks = vec![a, b, m];
        p.assets.push(Asset {
            id: "x".into(),
            storage: "absolute".into(),
            path: "/x.wav".into(),
            relative_path: String::new(),
            sample_rate: 48000.0,
            duration_seconds: 1.0,
            channels: 1,
            raw: yamaar_core::Obj::new(),
        });
        p.clips.push(Clip::new_audio(10, 1, "x", 4.0, 2.0));
        p.clips.push(Clip::new_audio(11, 1, "x", 8.0, 1.0));
        p.clips.push(Clip::new_audio(12, 2, "x", 0.0, 1.0));
        p
    }

    #[test]
    fn the_range_is_first_start_to_last_end_of_the_sounding_clips() {
        let p = project();
        assert_eq!(render_range(&p, &p.tracks[0]), Some((4.0, 9.0)));
        // a clip without its asset does not sound
        let mut q = p.clone();
        q.clips[1].asset_id = "gone".into();
        assert_eq!(render_range(&q, &q.tracks[0]), Some((4.0, 6.0)));
        assert_eq!(render_range(&p, &p.tracks[2]), None);
    }

    #[test]
    fn the_isolated_project_has_only_the_track_at_unity_and_a_neutral_master() {
        let p = project();
        let (d, s, e) = isolated_project(&p, 1).unwrap();
        assert_eq!((s, e), (4.0, 9.0));
        assert_eq!(d.tracks.len(), 2, "the track and the master");
        assert_eq!(d.clips.len(), 2, "its own clips only");
        let t = &d.tracks[0];
        assert_eq!(
            (t.volume, t.pan, t.mute, t.parent_id),
            (1.0, 0.0, false, -1)
        );
        let m = d
            .tracks
            .iter()
            .find(|t| t.kind == TrackKind::Master)
            .unwrap();
        assert_eq!((m.volume, m.pan), (1.0, 0.0));
        // the original is untouched
        assert_eq!(p.tracks[0].volume, 0.5);
        assert!(isolated_project(&p, 99).is_err());
    }

    #[test]
    fn the_checks_say_why_a_track_cannot_be_frozen_or_bounced() {
        let mut p = project();
        assert!(check(&p, 1, true, false).is_ok());
        assert!(check(&p, 3, true, false)
            .unwrap_err()
            .contains("Only audio and MIDI"));
        assert!(check(&p, 99, true, false).is_err());
        p.tracks[0].armed = true;
        assert!(check(&p, 1, true, false).unwrap_err().contains("Disarm"));
        p.tracks[0].armed = false;
        p.tracks[1].kind = TrackKind::Midi;
        assert!(check(&p, 2, false, true).unwrap_err().contains("new track"));
        p.clips.retain(|c| c.track_id != 1);
        assert!(check(&p, 1, true, false)
            .unwrap_err()
            .contains("nothing to render"));
        let mut q = project();
        q.tracks[0].set_freeze(10, &[]);
        assert!(check(&q, 1, true, false)
            .unwrap_err()
            .contains("already frozen"));
        assert!(check(&q, 1, false, true).unwrap_err().contains("Unfreeze"));
    }

    #[test]
    fn sidechain_sources_are_found_transitively_and_never_include_the_track() {
        let mut p = project();
        let mut e = yamaar_model::Effect::new(1, yamaar_model::EffectKind::Compressor, vec![]);
        let mut sc = yamaar_core::Obj::new();
        sc.set("track", yamaar_core::Value::Num(2.0));
        e.raw.set("sidechain", yamaar_core::Value::Obj(sc));
        p.tracks[0].effects.push(e);
        assert_eq!(sidechain_sources(&p, 1), vec![2]);
        let (d, _, _) = isolated_project(&p, 1).unwrap();
        assert!(
            d.tracks.iter().any(|t| t.id == 2 && t.mute),
            "the source stays, silent"
        );
    }
}
