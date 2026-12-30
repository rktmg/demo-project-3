//! What a project holds, in the few figures and shapes the Dashboard draws of it: its cover, a template's preview and the
//! open project's card. It is always read from the project itself; nothing here is made up for a project that could not
//! be read (it has no summary, and the Dashboard says so).

use yamaar_model::{Project, TrackKind};

/// Lanes kept for the drawing (a cover has no room for more).
pub const LANES_KEPT: usize = 10;
/// Clips kept per lane.
const CLIPS_KEPT: usize = 24;
/// Rack channels and steps of the step grid.
const GRID_ROWS: usize = 5;
const GRID_STEPS: usize = 16;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Lane {
    /// 0xAARRGGBB
    pub colour: u32,
    /// Inside a folder.
    pub child: bool,
    /// A folder or a return: it holds no clips of its own.
    pub bus: bool,
    /// Start and length of each clip, as parts (0..=1) of the song.
    pub clips: Vec<(f32, f32)>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct GridRow {
    pub colour: u32,
    /// Bit `n` is set when step `n` is on.
    pub steps: u32,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct ProjectSummary {
    pub bpm: f64,
    pub sig: (i64, i64),
    /// Tracks other than the Master.
    pub tracks: usize,
    pub clips: usize,
    pub effects: usize,
    pub channels: usize,
    pub patterns: usize,
    /// Length of the arrangement in seconds (0: nothing on the timeline).
    pub seconds: f64,
    pub lanes: Vec<Lane>,
    pub grid: Vec<GridRow>,
    pub metronome: bool,
    /// Root (0 = C) and scale of the project's key, when it has one the New project panel offers.
    pub key: Option<(usize, usize)>,
}

/// The key the piano roll snaps to, as the project file keeps it.
fn key_of(p: &Project) -> Option<(usize, usize)> {
    let int = |k: &str| p.settings.raw.get(k)?.as_f64().map(|v| v as i64);
    let (root, scale) = (int("scaleRoot")?, int("scaleType")?);
    ((0..12).contains(&root) && (0..super::KEY_SCALES as i64).contains(&scale))
        .then_some((root as usize, scale as usize))
}

impl ProjectSummary {
    pub fn from_project(p: &Project) -> ProjectSummary {
        let rack = yamaar_model::rack::Rack::read(&p.raw);
        let end = p
            .clips
            .iter()
            .map(|c| c.start + c.length)
            .filter(|e| e.is_finite())
            .fold(0.0, f64::max);
        // a short song still shows four bars, so that one clip does not look like a whole arrangement
        let span = end.max(4.0 * p.settings.sig_num.max(1) as f64);
        let real: Vec<_> = p
            .tracks
            .iter()
            .filter(|t| t.kind != TrackKind::Master)
            .collect();
        let lanes = real
            .iter()
            .take(LANES_KEPT)
            .map(|t| Lane {
                colour: t.colour,
                child: t.parent_id >= 0,
                bus: matches!(t.kind, TrackKind::Folder | TrackKind::Return),
                clips: p
                    .clips
                    .iter()
                    .filter(|c| c.track_id == t.id && c.start.is_finite() && c.length > 0.0)
                    .take(CLIPS_KEPT)
                    .map(|c| ((c.start.max(0.0) / span) as f32, (c.length / span) as f32))
                    .collect(),
            })
            .collect();
        let grid = rack
            .as_ref()
            .and_then(|r| r.patterns.first().map(|pat| (r, pat)))
            .map(|(r, pat)| {
                r.channels
                    .iter()
                    .take(GRID_ROWS)
                    .map(|ch| GridRow {
                        colour: ch.colour,
                        steps: pat
                            .rows
                            .iter()
                            .filter(|row| row.channel == ch.id)
                            .flat_map(|row| &row.steps)
                            .filter(|s| s.on && s.index < GRID_STEPS)
                            .fold(0, |bits, s| bits | 1 << s.index),
                    })
                    .collect()
            })
            .unwrap_or_default();
        ProjectSummary {
            bpm: p.settings.bpm,
            sig: (p.settings.sig_num, p.settings.sig_den),
            tracks: real.len(),
            clips: p.clips.len(),
            effects: p.tracks.iter().map(|t| t.effects.len()).sum(),
            channels: rack.as_ref().map_or(0, |r| r.channels.len()),
            patterns: rack.as_ref().map_or(0, |r| r.patterns.len()),
            seconds: if p.settings.bpm > 0.0 {
                yamaar_model::tempo::Clock::of(p).seconds(end)
            } else {
                0.0
            },
            lanes,
            grid,
            metronome: p.settings.metronome_on,
            key: key_of(p),
        }
    }

    /// "96 BPM  ·  4/4  ·  9 tracks"
    pub fn facts(&self) -> String {
        format!(
            "{} BPM  ·  {}/{}  ·  {}",
            self.bpm_text(),
            self.sig.0,
            self.sig.1,
            count(self.tracks, "track")
        )
    }

    pub fn bpm_text(&self) -> String {
        if (self.bpm - self.bpm.round()).abs() < 0.005 {
            format!("{:.0}", self.bpm)
        } else {
            format!("{:.2}", self.bpm)
        }
    }

    /// What a template makes, in words: "9 tracks, 3 clips, 5 Beat Station channels, 2 effects".
    pub fn contents(&self) -> String {
        let mut v = vec![count(self.tracks, "track")];
        if self.clips > 0 {
            v.push(count(self.clips, "clip"));
        }
        if self.channels > 0 {
            v.push(count(self.channels, "Beat Station channel"));
        }
        if self.effects > 0 {
            v.push(count(self.effects, "effect"));
        }
        v.join(", ")
    }
}

/// "1 track", "2 tracks"
pub fn count(n: usize, what: &str) -> String {
    format!("{n} {what}{}", if n == 1 { "" } else { "s" })
}

#[cfg(test)]
mod tests {
    use super::*;
    use yamaar_model::{Clip, Track};

    #[test]
    fn a_summary_holds_the_projects_own_tracks_clips_and_length() {
        let mut p = Project::new("a", "A");
        p.settings.bpm = 120.0;
        let mut bass = Track::new(1, "Bass", TrackKind::Midi);
        bass.colour = 0xff11_2233;
        p.tracks = vec![
            bass,
            Track::new(2, "Bus", TrackKind::Folder),
            Track::new(3, "Master", TrackKind::Master),
        ];
        p.clips = vec![
            Clip::new_audio(1, 1, "", 0.0, 8.0),
            Clip::new_audio(2, 1, "", 24.0, 8.0),
        ]
        .into();
        let s = ProjectSummary::from_project(&p);
        assert_eq!((s.tracks, s.clips), (2, 2), "the Master is not counted");
        assert_eq!(s.seconds, 16.0, "32 beats at 120 BPM");
        assert_eq!(s.lanes[0].colour, 0xff11_2233);
        assert_eq!(s.lanes[0].clips, vec![(0.0, 0.25), (0.75, 0.25)]);
        assert!(s.lanes[1].bus && s.lanes[1].clips.is_empty());
        assert!(s.grid.is_empty(), "no rack, no step grid");
        assert_eq!(s.facts(), "120 BPM  ·  4/4  ·  2 tracks");
        assert_eq!(s.contents(), "2 tracks, 2 clips");
    }

    #[test]
    fn an_empty_project_has_no_length() {
        let s = ProjectSummary::from_project(&Project::new("e", "E"));
        assert_eq!((s.tracks, s.clips, s.seconds), (0, 0, 0.0));
        assert_eq!(s.contents(), "0 tracks");
    }
}
