//! Putting recorded takes into the project (port of the JUCE `MockProject::addRecordedTakes`): every take becomes an audio
//! clip on its track; older clips under it are shortened or split around it (non-destructive: only start, length and the
//! offset into their file change), so undoing the edit brings them back.

use crate::{Asset, Clip, ClipKind, Project, TrackKind};
use yamaar_core::Obj;

/// One recorded take, ready to become an audio clip: the file and where its clip goes (latency compensation and punch
/// range already applied). The file holds all of the audio that was captured; the clip shows a part of it.
#[derive(Clone, Debug, PartialEq)]
pub struct RecordedTake {
    pub track_id: i64,
    /// Absolute path of the WAV file.
    pub path: String,
    pub channels: i64,
    pub sample_rate: f64,
    /// The whole file.
    pub duration_seconds: f64,
    /// The clip on the timeline, in beats.
    pub start_beats: f64,
    pub length_beats: f64,
    /// Where in the file the clip starts.
    pub offset_seconds: f64,
}

const EPS: f64 = 1.0e-9;

fn stem(path: &str) -> String {
    let name = path.rsplit(['/', '\\']).next().unwrap_or(path);
    match name.rfind('.') {
        Some(i) if i > 0 => name[..i].to_string(),
        _ => name.to_string(),
    }
}

/// The project's asset for `path` (made when it does not exist yet); returns its id.
fn register_asset(p: &mut Project, t: &RecordedTake) -> String {
    if let Some(a) = p.assets.iter().find(|a| a.path == t.path) {
        return a.id.clone();
    }
    let mut n = p.assets.len() + 1;
    while p.assets.iter().any(|a| a.id == format!("asset-{n}")) {
        n += 1;
    }
    let id = format!("asset-{n}");
    p.assets.push(Asset {
        id: id.clone(),
        storage: "absolute".into(),
        path: t.path.clone(),
        relative_path: String::new(),
        sample_rate: t.sample_rate,
        duration_seconds: t.duration_seconds,
        channels: t.channels,
        raw: Obj::new(),
    });
    id
}

/// Adds the takes as clips; returns the ids of the new clips. A take for a track that is gone, is not an audio track,
/// or has no length is skipped. A frozen track plays its rendered clip, so its takes are skipped too.
pub fn add_recorded_takes(p: &mut Project, takes: &[RecordedTake]) -> Vec<i64> {
    let clock = crate::tempo::Clock::of(p);
    let mut added: Vec<i64> = Vec::new();
    for tk in takes {
        let ok = p
            .track(tk.track_id)
            .is_some_and(|t| t.kind == TrackKind::Audio && !t.is_frozen());
        if !ok || tk.length_beats <= 0.0 {
            continue;
        }
        let (a, b) = (tk.start_beats, tk.start_beats + tk.length_beats);
        // recording over audio: what was there and the new recording become takes (see `takes`)
        let old = crate::takes::covered(p, tk.track_id, a, b);
        let was = old.iter().find_map(crate::takes::group_of);
        let was = was.and_then(|g| crate::takes::group(p, g));
        let mut next_id = p.clips.iter().map(|c| c.id).max().unwrap_or(0) + 1;
        let (mut keep, mut pieces) = (Vec::new(), Vec::new());
        for c in std::mem::take(&mut p.clips) {
            let covered =
                c.track_id == tk.track_id && c.start < b - EPS && c.start + c.length > a + EPS;
            if !covered {
                keep.push(c);
                continue;
            }
            let end = c.start + c.length;
            if c.start < a {
                let mut left = c.clone();
                left.length = a - c.start;
                left.source_length = left.source_length.min(left.length);
                pieces.push(left);
            }
            if end > b {
                let mut right = c.clone();
                if c.start < a {
                    right.id = next_id;
                    next_id += 1;
                }
                let offset = right.source_offset_seconds;
                crate::tempo::trim_start(&mut right, &clock, b);
                if c.asset_id.is_empty() {
                    right.source_offset_seconds = offset;
                }
                right.source_length = right.source_length.min(right.length);
                pieces.push(right);
            }
        }
        keep.extend(pieces);
        p.clips = keep.into();

        let asset_id = register_asset(p, tk);
        let id = p.clips.iter().map(|c| c.id).max().unwrap_or(0) + 1;
        let mut clip = Clip::new_audio(id, tk.track_id, &asset_id, tk.start_beats, tk.length_beats);
        clip.kind = ClipKind::Audio;
        clip.name = stem(&tk.path);
        clip.source_offset_seconds = tk.offset_seconds;
        p.clips.push(clip);
        added.push(id);
        crate::takes::record_over(p, old, was, id);
    }
    // a later take of the same recording may have taken the place of an earlier one
    added.retain(|id| p.clips.iter().any(|c| c.id == *id));
    added
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Track;

    fn project() -> Project {
        let mut p = Project::new("p", "P");
        p.settings.bpm = 120.0;
        p.tracks.push(Track::new(1, "Vox", TrackKind::Audio));
        p.tracks.push(Track::new(2, "Keys", TrackKind::Midi));
        p
    }
    fn take(track: i64, path: &str, start: f64, len: f64) -> RecordedTake {
        RecordedTake {
            track_id: track,
            path: path.into(),
            channels: 1,
            sample_rate: 48000.0,
            duration_seconds: 10.0,
            start_beats: start,
            length_beats: len,
            offset_seconds: 0.25,
        }
    }
    fn old_clip(p: &mut Project, start: f64, len: f64) -> i64 {
        p.assets.push(Asset {
            id: "asset-1".into(),
            storage: "absolute".into(),
            path: "/old.wav".into(),
            relative_path: String::new(),
            sample_rate: 48000.0,
            duration_seconds: 20.0,
            channels: 1,
            raw: Obj::new(),
        });
        let id = p.clips.iter().map(|c| c.id).max().unwrap_or(0) + 1;
        p.clips.push(Clip::new_audio(id, 1, "asset-1", start, len));
        id
    }
    fn on_track(p: &Project) -> Vec<&Clip> {
        let mut v: Vec<&Clip> = p.clips.iter().filter(|c| c.track_id == 1).collect();
        v.sort_by(|a, b| a.start.total_cmp(&b.start));
        v
    }

    #[test]
    fn a_take_becomes_an_audio_clip_with_its_asset_and_offset() {
        let mut p = project();
        let ids = add_recorded_takes(&mut p, &[take(1, "/r/Vox Take 1.wav", 2.0, 4.0)]);
        assert_eq!(ids.len(), 1);
        let c = &p.clips[0];
        assert_eq!((c.track_id, c.start, c.length), (1, 2.0, 4.0));
        assert_eq!(c.name, "Vox Take 1");
        assert_eq!(c.source_offset_seconds, 0.25);
        let a = p.asset(&c.asset_id).unwrap();
        assert_eq!(
            (a.path.as_str(), a.channels, a.sample_rate),
            ("/r/Vox Take 1.wav", 1, 48000.0)
        );
    }

    #[test]
    fn recording_over_a_clip_shortens_it_and_the_rest_keeps_its_audio_in_place() {
        let mut p = project();
        let old = old_clip(&mut p, 0.0, 8.0);
        add_recorded_takes(&mut p, &[take(1, "/r/T.wav", 2.0, 3.0)]);
        let v = on_track(&p);
        assert_eq!(v.len(), 3); // before, take, after
        assert_eq!((v[0].id, v[0].start, v[0].length), (old, 0.0, 2.0));
        assert_eq!((v[1].start, v[1].length), (2.0, 3.0));
        assert_eq!((v[2].start, v[2].length), (5.0, 3.0));
        assert_ne!(v[2].id, old);
        // the old audio continues where it was: the offset into the old file moved with the start (5 beats at 120 bpm)
        assert!((v[2].source_offset_seconds - 2.5).abs() < 1e-9);
        assert_eq!(v[2].asset_id, v[0].asset_id);
    }

    #[test]
    fn a_take_that_covers_an_older_one_exactly_replaces_it() {
        let mut p = project();
        add_recorded_takes(&mut p, &[take(1, "/r/Vox Take 1.wav", 4.0, 8.0)]);
        add_recorded_takes(&mut p, &[take(1, "/r/Vox Take 2.wav", 4.0, 8.0)]);
        let v = on_track(&p);
        assert_eq!(v.len(), 1);
        assert_eq!(v[0].name, "Vox Take 2");
        // the first file is still an asset (the file stays on disk)
        assert_eq!(p.assets.len(), 2);
    }

    #[test]
    fn a_clip_after_the_take_keeps_its_id_when_nothing_is_before_it() {
        let mut p = project();
        let old = old_clip(&mut p, 0.0, 8.0);
        add_recorded_takes(&mut p, &[take(1, "/r/T.wav", 0.0, 3.0)]);
        let v = on_track(&p);
        assert_eq!(v.len(), 2);
        assert_eq!((v[1].id, v[1].start, v[1].length), (old, 3.0, 5.0));
    }

    #[test]
    fn two_takes_of_one_pass_do_not_cut_each_other_and_other_tracks_are_untouched() {
        let mut p = project();
        p.tracks.push(Track::new(3, "Gtr", TrackKind::Audio));
        add_recorded_takes(
            &mut p,
            &[
                take(1, "/r/a.wav", 1.0, 2.0),
                take(3, "/r/b.wav", 1.0, 2.0),
                take(1, "/r/a2.wav", 3.0, 2.0),
            ],
        );
        assert_eq!(p.clips.len(), 3);
        assert_eq!(p.clips.iter().filter(|c| c.track_id == 1).count(), 2);
    }

    #[test]
    fn takes_for_missing_midi_or_empty_targets_are_skipped() {
        let mut p = project();
        let n = add_recorded_takes(
            &mut p,
            &[
                take(99, "/r/x.wav", 0.0, 1.0),
                take(2, "/r/y.wav", 0.0, 1.0),
                take(1, "/r/z.wav", 0.0, 0.0),
            ],
        );
        assert!(n.is_empty() && p.clips.is_empty() && p.assets.is_empty());
    }

    #[test]
    fn the_recorded_clip_survives_save_and_reopen_with_its_track_input() {
        let mut p = project();
        {
            let t = p.track_mut(1).unwrap();
            t.input_channel = 2;
            t.input_stereo = true;
            t.monitor_input = true;
            t.armed = true;
        }
        add_recorded_takes(&mut p, &[take(1, "/r/T.wav", 1.0, 2.0)]);
        let back = Project::from_value(&p.to_value()).unwrap();
        let t = back.track(1).unwrap();
        assert_eq!(
            (t.input_channel, t.input_stereo, t.monitor_input, t.armed),
            (2, true, true, true)
        );
        let c = &back.clips[0];
        assert_eq!(
            (c.start, c.length, c.source_offset_seconds),
            (1.0, 2.0, 0.25)
        );
        assert_eq!(back.asset(&c.asset_id).unwrap().path, "/r/T.wav");
    }
}
