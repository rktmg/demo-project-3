//! Input monitoring: which capture channels an armed audio track lets the player hear while playing or recording.
//! The renderer mixes them into the track's strip (before its inserts), so they pass through the inserts, the fader and
//! the pan like a clip would. This file only decides the routing; `offline::Renderer::render_live` mixes the samples.

use yamaar_model::{Project, TrackKind};

/// Where a monitored strip takes its input: capture channel `left`, and `right` for a stereo pair. A mono input is heard
/// on both sides.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct MonitorTap {
    pub left: usize,
    pub right: Option<usize>,
}

impl MonitorTap {
    /// The capture channel heard on the strip's right side.
    pub fn right_channel(&self) -> usize {
        self.right.unwrap_or(self.left)
    }
}

/// `(track id, tap)` for every armed audio track with its monitor switch on whose input channel(s) the device has
/// (`num_inputs` = the capture channels open now). Tracks whose input is missing are left out (they record nothing
/// either; `recorder::session::recording_inputs` says so).
pub fn monitor_taps(p: &Project, num_inputs: usize) -> Vec<(i64, MonitorTap)> {
    p.tracks
        .iter()
        .filter(|t| t.kind == TrackKind::Audio && t.armed && t.monitor_input)
        .filter_map(|t| {
            let left = t.input_channel.max(0) as usize;
            let right = t.input_stereo.then_some(left + 1);
            let last = right.unwrap_or(left);
            (last < num_inputs).then_some((t.id, MonitorTap { left, right }))
        })
        .collect()
}

/// True when some armed audio track has its monitor switch on, whatever the device offers (decides whether the capture
/// is opened at all).
pub fn wants_monitoring(p: &Project) -> bool {
    !monitor_taps(p, usize::MAX).is_empty()
}

#[cfg(test)]
mod tests {
    use super::*;
    use yamaar_model::Track;

    fn project() -> Project {
        let mut p = Project::new("p", "p");
        p.tracks.clear();
        for (id, kind) in [
            (1, TrackKind::Audio),
            (2, TrackKind::Audio),
            (3, TrackKind::Midi),
        ] {
            let mut t = Track::new(id, "t", kind);
            t.armed = true;
            t.monitor_input = true;
            p.tracks.push(t);
        }
        p
    }

    #[test]
    fn only_armed_audio_tracks_with_the_monitor_on_are_heard() {
        let mut p = project();
        p.tracks[1].monitor_input = false;
        let taps = monitor_taps(&p, 2);
        assert_eq!(taps.len(), 1, "track 2 has no monitor, track 3 is MIDI");
        assert_eq!(taps[0].0, 1);
        p.tracks[0].armed = false;
        assert!(monitor_taps(&p, 2).is_empty());
    }

    #[test]
    fn the_capture_is_wanted_only_while_a_track_asks_for_it() {
        let mut p = project();
        assert!(wants_monitoring(&p));
        for t in p.tracks.iter_mut() {
            t.monitor_input = false;
        }
        assert!(!wants_monitoring(&p));
    }

    #[test]
    fn a_mono_input_is_heard_on_both_sides() {
        let mut p = project();
        p.tracks[0].input_channel = 1;
        let t = monitor_taps(&p, 2)[0].1;
        assert_eq!((t.left, t.right_channel()), (1, 1));
    }

    #[test]
    fn a_stereo_pair_uses_its_two_channels() {
        let mut p = project();
        p.tracks[0].input_stereo = true;
        let t = monitor_taps(&p, 2)[0].1;
        assert_eq!((t.left, t.right_channel()), (0, 1));
    }

    #[test]
    fn an_input_the_device_does_not_have_is_left_out() {
        let mut p = project();
        p.tracks[1].armed = false;
        p.tracks[0].input_channel = 1;
        p.tracks[0].input_stereo = true; // needs 1 + 2
        assert!(monitor_taps(&p, 2).is_empty());
        assert_eq!(monitor_taps(&p, 3).len(), 1);
        assert!(monitor_taps(&p, 0).is_empty());
    }
}
