//! One recording from the user's point of view (port of the session part of the JUCE `AudioEngine`: `startRecording`,
//! `getRecordingLatency`, `deliverPass`, `getLiveRecording`, `recordingFinished`): which armed tracks record from which
//! inputs, where each finished pass lands on the timeline (latency, punch range), what the user is told, and what the
//! recording view draws. Pure logic over the project and the recorder's results: no device, no thread, no file access.

use super::{place_take, LiveView, RecordInput, RecordedPass, PEAK_FRAMES};
use std::collections::BTreeMap;
use std::path::Path;
use yamaar_model::tempo::Clock;
use yamaar_model::{Project, RecordedTake, TrackKind};

/// Largest recording offset, in samples, either way (the Settings "Rec. offset" slider allows +-10000).
pub const MAX_OFFSET: i64 = 100_000;

pub fn beats_to_frames(beats: f64, bpm: f64, rate: f64) -> i64 {
    (beats * 60.0 / bpm * rate).round() as i64
}

pub fn frames_to_beats(frames: i64, bpm: f64, rate: f64) -> f64 {
    frames as f64 * bpm / (60.0 * rate)
}

/// Where the transport starts for a recording that begins at `from` (`MockProject::toggleRecord`): with the metronome
/// on, `count_in_bars` bars of clicks come first; otherwise one bar of pre-roll when it is switched on and the playhead
/// is not at the start. Nothing is added when the transport is already rolling. The takes still begin at `from`.
/// Returns (transport start in beats, lead bars).
pub fn lead_in(
    from: f64,
    playing: bool,
    metronome_on: bool,
    count_in_bars: i64,
    preroll_on: bool,
    beats_per_bar: i64,
) -> (f64, i64) {
    let bars = if playing {
        0
    } else if metronome_on && count_in_bars > 0 {
        count_in_bars.min(2)
    } else if preroll_on && from > 0.0 {
        1
    } else {
        0
    };
    if bars == 0 {
        return (from, 0);
    }
    ((from - (beats_per_bar.max(1) * bars) as f64).max(0.0), bars)
}

/// Frames a take is moved earlier: the user's offset, the device's input and output latency, and the delay the playback
/// path adds (plug-ins). Positive = earlier.
pub fn recording_latency(offset: i64, input: i64, output: i64, playback_delay: i64) -> i64 {
    offset.clamp(-MAX_OFFSET, MAX_OFFSET) + input + output + playback_delay
}

/// The file name a track's takes start with: the track name without characters a file system dislikes ("Audio" when
/// nothing is left).
pub fn base_name(track_name: &str) -> String {
    let cleaned: String = track_name
        .chars()
        .filter(|c| !c.is_control() && !"\"#@,;:<>*^|?\\/".contains(*c))
        .collect();
    let t = cleaned.trim();
    if t.is_empty() {
        "Audio".into()
    } else {
        t.to_string()
    }
}

/// The inputs to record: one per armed audio track whose input channel(s) the device has. `warnings` lists the armed
/// tracks that cannot record. Err = nothing to record (the message for the user).
pub fn recording_inputs(
    p: &Project,
    num_inputs: usize,
    folder: &Path,
) -> Result<(Vec<RecordInput>, Vec<String>), String> {
    if num_inputs == 0 {
        return Err("No audio input is open (Settings > Audio).".into());
    }
    let (mut inputs, mut warnings) = (Vec::new(), Vec::new());
    for t in p
        .tracks
        .iter()
        .filter(|t| t.kind == TrackKind::Audio && t.armed)
    {
        let left = t.input_channel.max(0) as usize;
        let right = t.input_stereo.then_some(left + 1);
        if left >= num_inputs || right.is_some_and(|r| r >= num_inputs) {
            let which = if t.input_stereo {
                format!("{} + {}", left + 1, left + 2)
            } else {
                format!("{}", left + 1)
            };
            warnings.push(format!(
                "\"{}\" was not recorded: its input ({which}) is not available on this device.",
                t.name
            ));
            continue;
        }
        inputs.push(RecordInput {
            track_id: t.id as u64,
            left,
            right,
            folder: folder.to_path_buf(),
            base_name: base_name(&t.name),
        });
    }
    if inputs.is_empty() {
        return Err(warnings
            .first()
            .cloned()
            .unwrap_or_else(|| "Arm an audio or MIDI track (R) to record.".into()));
    }
    Ok((inputs, warnings))
}

/// What the recording view draws while recording (one peak, 0..1, per `beats_per_peak`, the first at `start_beats`).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct LiveRecording {
    pub active: bool,
    pub start_beats: f64,
    pub beats_per_peak: f64,
    pub visible_from: f64,
    /// The part that becomes the clip; negative = no end.
    pub visible_to: f64,
    pub peaks: BTreeMap<u64, Vec<f32>>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct RecordingSession {
    pub rate: f64,
    pub clock: Clock,
    pub latency: i64,
    pub range_start: i64,
    pub punch_in: i64,
    pub punch_out: i64,
    pub passes: usize,
    pub takes: usize,
    pub warnings: Vec<String>,
    pub device_lost: bool,
}

fn file_name(path: &str) -> &str {
    path.rsplit(['/', '\\']).next().unwrap_or(path)
}

impl RecordingSession {
    /// `from_beats`: where the transport starts; a punch range is used only when `punch_out > punch_in >= 0`.
    pub fn new(
        rate: f64,
        bpm: f64,
        latency: i64,
        from_beats: f64,
        punch_in_beats: f64,
        punch_out_beats: f64,
    ) -> RecordingSession {
        let clock = Clock::constant(bpm);
        RecordingSession::in_song(
            rate,
            clock,
            latency,
            from_beats,
            (punch_in_beats, punch_out_beats),
        )
    }

    /// [`RecordingSession::new`] in a song whose tempo may change.
    pub fn in_song(
        rate: f64,
        clock: Clock,
        latency: i64,
        from_beats: f64,
        (punch_in_beats, punch_out_beats): (f64, f64),
    ) -> RecordingSession {
        let punch = punch_in_beats >= 0.0 && punch_out_beats > punch_in_beats;
        RecordingSession {
            rate,
            latency,
            range_start: clock.frames(from_beats.max(0.0), rate),
            punch_in: if punch {
                clock.frames(punch_in_beats, rate)
            } else {
                -1
            },
            punch_out: if punch {
                clock.frames(punch_out_beats, rate)
            } else {
                -1
            },
            passes: 0,
            takes: 0,
            warnings: Vec::new(),
            device_lost: false,
            clock,
        }
    }

    fn beats(&self, frames: i64) -> f64 {
        if self.clock.changes() {
            return self.clock.beat(frames as f64 / self.rate);
        }
        frames_to_beats(frames, self.clock.base(), self.rate)
    }

    /// The beats that `frames` frames from frame `at` on last.
    fn length_in_beats(&self, at: i64, frames: i64) -> f64 {
        if self.clock.changes() {
            return self.beats(at + frames) - self.beats(at);
        }
        self.beats(frames)
    }

    /// Turns a finished pass into takes for the project (see `yamaar_model::recorded::add_recorded_takes`) and collects
    /// what the user should be told.
    pub fn deliver_pass(&mut self, pass: &RecordedPass, p: &Project) -> Vec<RecordedTake> {
        let first = self.passes == 0;
        // a pass that lies wholly before the take's start (the count-in / pre-roll, or a stray piece while the transport
        // is being moved there) does not use up the start: the next pass is still the first one
        if !(first && pass.start_frame + pass.frames <= self.range_start) {
            self.passes += 1;
        }
        let mut range_start = if first {
            self.range_start
        } else {
            pass.start_frame
        };
        if self.punch_in >= 0 {
            range_start = range_start.max(self.punch_in);
        }
        let mut takes = Vec::new();
        for f in &pass.files {
            let path = f.file.to_string_lossy().into_owned();
            let name = file_name(&path).to_string();
            if !f.error.is_empty() {
                self.warnings.push(format!("\"{name}\": {}", f.error));
            }
            let frames = (f.frames as i64).min(pass.frames);
            if frames <= 0 {
                continue;
            }
            let audio_track = p
                .track(f.track_id as i64)
                .is_some_and(|t| t.kind == TrackKind::Audio);
            if !audio_track {
                self.warnings.push(format!(
                    "\"{name}\" was kept on disk: its track was deleted while recording."
                ));
                continue;
            }
            let Some(place) = place_take(
                pass.start_frame,
                frames,
                self.latency,
                range_start,
                self.punch_out,
            ) else {
                self.warnings.push(format!(
                    "\"{name}\" has nothing inside the punch range; the file was kept."
                ));
                continue;
            };
            takes.push(RecordedTake {
                track_id: f.track_id as i64,
                path,
                channels: f.channels as i64,
                sample_rate: self.rate,
                duration_seconds: frames as f64 / self.rate,
                start_beats: self.beats(place.clip_start),
                length_beats: self.length_in_beats(place.clip_start, place.length),
                offset_seconds: place.file_offset as f64 / self.rate,
            });
        }
        if pass.dropped_frames > 0 {
            self.warnings.push(format!(
                "{:.2} s of audio could not be written in time (the disk was too slow) and were replaced by silence.",
                pass.dropped_frames as f64 / self.rate
            ));
        }
        self.takes += takes.len();
        takes
    }

    /// The recorder stopped without the Stop button (the audio device stopped or changed).
    pub fn mark_device_lost(&mut self) {
        self.device_lost = true;
    }

    /// The message when everything is written (`recordingFinished`): the status text, and the warnings alone for a dialog.
    pub fn finished_text(&self, folder: &Path) -> String {
        let mut warnings = self.warnings.clone();
        if self.device_lost {
            warnings.insert(
                0,
                "Recording stopped because the audio device stopped or changed.".into(),
            );
        }
        let mut text = if self.takes > 0 {
            format!(
                "Recorded {} {} to {}.",
                self.takes,
                if self.takes == 1 { "take" } else { "takes" },
                folder.display()
            )
        } else {
            "Recording finished - nothing was recorded.".to_string()
        };
        if !warnings.is_empty() {
            text.push(' ');
            text.push_str(&warnings.join(" "));
        }
        text
    }

    /// What to draw now (`getLiveRecording`).
    pub fn live(&self, view: &LiveView) -> LiveRecording {
        if !view.active {
            return LiveRecording::default();
        }
        let mut from = if self.passes == 0 {
            view.start_frame.max(self.range_start)
        } else {
            view.start_frame
        };
        if self.punch_in >= 0 {
            from = from.max(self.punch_in);
        }
        let mut out = LiveRecording {
            active: true,
            start_beats: self.beats(view.start_frame - self.latency),
            beats_per_peak: self.length_in_beats(view.start_frame, PEAK_FRAMES as i64),
            visible_from: self.beats(from),
            visible_to: if self.punch_out >= 0 {
                self.beats(self.punch_out)
            } else {
                -1.0
            },
            peaks: BTreeMap::new(),
        };
        for (id, peaks) in view.track_ids.iter().zip(&view.peaks) {
            out.peaks.insert(*id, peaks.clone());
        }
        out
    }
}

#[cfg(test)]
mod lead_in_tests {
    use super::lead_in;

    #[test]
    fn the_count_in_comes_first_with_the_metronome_on() {
        assert_eq!(lead_in(16.0, false, true, 1, false, 4), (12.0, 1));
        assert_eq!(lead_in(16.0, false, true, 2, false, 3), (10.0, 2));
        assert_eq!(
            lead_in(2.0, false, true, 2, false, 4),
            (0.0, 2),
            "not before the start"
        );
    }

    #[test]
    fn without_the_metronome_pre_roll_is_one_bar_and_needs_room() {
        assert_eq!(lead_in(8.0, false, false, 1, true, 4), (4.0, 1));
        assert_eq!(
            lead_in(0.0, false, false, 1, true, 4),
            (0.0, 0),
            "at the very start there is no room"
        );
        assert_eq!(lead_in(8.0, false, false, 1, false, 4), (8.0, 0));
    }

    #[test]
    fn the_count_in_wins_over_pre_roll_and_none_means_none() {
        assert_eq!(lead_in(8.0, false, true, 1, true, 4), (4.0, 1));
        assert_eq!(
            lead_in(8.0, false, true, 0, true, 4),
            (4.0, 1),
            "count-in none: pre-roll applies"
        );
        assert_eq!(lead_in(8.0, false, true, 0, false, 4), (8.0, 0));
    }

    #[test]
    fn a_running_transport_gets_no_lead_in() {
        assert_eq!(lead_in(8.0, true, true, 2, true, 4), (8.0, 0));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::recorder::RecordedFile;
    use std::path::PathBuf;
    use yamaar_model::Track;

    fn project() -> Project {
        let mut p = Project::new("p", "P");
        let mut v = Track::new(1, "Vox", TrackKind::Audio);
        v.armed = true;
        p.tracks.push(v);
        p.tracks.push(Track::new(2, "Keys", TrackKind::Midi));
        p
    }
    fn pass(start: i64, frames: i64, dropped: i64, track: u64, file_frames: u64) -> RecordedPass {
        RecordedPass {
            start_frame: start,
            frames,
            dropped_frames: dropped,
            files: vec![RecordedFile {
                track_id: track,
                file: PathBuf::from("/r/Vox Take 1.wav"),
                channels: 1,
                frames: file_frames,
                peak: 0.5,
                error: String::new(),
            }],
        }
    }

    #[test]
    fn beats_and_frames_agree() {
        assert_eq!(beats_to_frames(2.0, 120.0, 48000.0), 48000);
        assert!((frames_to_beats(48000, 120.0, 48000.0) - 2.0).abs() < 1e-12);
    }

    #[test]
    fn latency_adds_the_offset_the_device_and_the_playback_delay() {
        assert_eq!(recording_latency(10, 100, 200, 30), 340);
        assert_eq!(recording_latency(-50, 0, 0, 0), -50);
        assert_eq!(recording_latency(1_000_000, 0, 0, 0), MAX_OFFSET);
    }

    #[test]
    fn base_names_drop_illegal_characters() {
        assert_eq!(base_name("Lead: Vox/1?"), "Lead Vox1");
        assert_eq!(base_name("  "), "Audio");
        assert_eq!(base_name("???"), "Audio");
    }

    #[test]
    fn armed_audio_tracks_become_inputs_and_midi_tracks_are_ignored() {
        let mut p = project();
        p.track_mut(2).unwrap().armed = true;
        let (ins, w) = recording_inputs(&p, 2, Path::new("/rec")).unwrap();
        assert_eq!(ins.len(), 1);
        assert_eq!((ins[0].track_id, ins[0].left, ins[0].right), (1, 0, None));
        assert_eq!(ins[0].base_name, "Vox");
        assert!(w.is_empty());
        p.track_mut(1).unwrap().input_channel = 2;
        p.track_mut(1).unwrap().input_stereo = true;
        let (ins, _) = recording_inputs(&p, 4, Path::new("/rec")).unwrap();
        assert_eq!((ins[0].left, ins[0].right), (2, Some(3)));
    }

    #[test]
    fn an_input_the_device_does_not_have_is_reported() {
        let mut p = project();
        p.track_mut(1).unwrap().input_channel = 5;
        let e = recording_inputs(&p, 2, Path::new("/rec")).unwrap_err();
        assert_eq!(
            e,
            "\"Vox\" was not recorded: its input (6) is not available on this device."
        );
        p.track_mut(1).unwrap().input_channel = 1;
        p.track_mut(1).unwrap().input_stereo = true; // inputs 2 + 3 on a 2-input device
        let e = recording_inputs(&p, 2, Path::new("/rec")).unwrap_err();
        assert!(e.contains("(2 + 3)"), "{e}");
        // one track fine, one not: the fine one records and the other is a warning
        let mut other = Track::new(3, "Gtr", TrackKind::Audio);
        other.armed = true;
        p.tracks.push(other);
        p.track_mut(1).unwrap().input_stereo = false;
        p.track_mut(1).unwrap().input_channel = 9;
        let (ins, w) = recording_inputs(&p, 2, Path::new("/rec")).unwrap();
        assert_eq!((ins.len(), w.len()), (1, 1));
        assert_eq!(ins[0].track_id, 3);
    }

    #[test]
    fn nothing_armed_and_no_input_open_have_their_own_messages() {
        let mut p = project();
        p.track_mut(1).unwrap().armed = false;
        assert_eq!(
            recording_inputs(&p, 2, Path::new("/r")).unwrap_err(),
            "Arm an audio or MIDI track (R) to record."
        );
        assert_eq!(
            recording_inputs(&p, 0, Path::new("/r")).unwrap_err(),
            "No audio input is open (Settings > Audio)."
        );
    }

    #[test]
    fn a_take_starts_where_recording_started_and_keeps_the_latency_as_a_handle() {
        let p = project();
        // recording from beat 2 (48000 frames at 120 bpm / 48 kHz), 300 frames of latency, 3 beats long
        let mut s = RecordingSession::new(48000.0, 120.0, 300, 2.0, -1.0, -1.0);
        let t = s.deliver_pass(&pass(48000, 72000, 0, 1, 72000), &p);
        assert_eq!(t.len(), 1);
        assert_eq!(t[0].start_beats, 2.0);
        assert!((t[0].offset_seconds - 300.0 / 48000.0).abs() < 1e-12);
        assert!((t[0].length_beats - frames_to_beats(72000 - 300, 120.0, 48000.0)).abs() < 1e-12);
        assert_eq!((t[0].channels, t[0].sample_rate), (1, 48000.0));
        assert!((t[0].duration_seconds - 1.5).abs() < 1e-12);
        assert_eq!(s.takes, 1);
    }

    #[test]
    fn a_pass_wholly_in_the_count_in_does_not_use_up_the_take_start() {
        let p = project();
        // recording from beat 8 (192000 frames); the transport starts one bar earlier
        let mut s = RecordingSession::new(48000.0, 120.0, 0, 8.0, -1.0, -1.0);
        let stray = s.deliver_pass(&pass(96000, 4800, 0, 1, 4800), &p);
        assert!(
            stray.is_empty(),
            "entirely before the start: nothing to place"
        );
        let t = s.deliver_pass(&pass(100800, 140000, 0, 1, 140000), &p);
        assert_eq!(t.len(), 1);
        assert_eq!(
            t[0].start_beats, 8.0,
            "the count-in part of the pass is cut off"
        );
        let later = s.deliver_pass(&pass(60000, 1000, 0, 1, 1000), &p);
        assert_eq!(
            later[0].start_beats,
            frames_to_beats(60000, 120.0, 48000.0),
            "later passes start where they began"
        );
    }

    #[test]
    fn a_later_pass_is_not_cut_at_the_first_start_but_the_punch_range_still_applies() {
        let p = project();
        let mut s = RecordingSession::new(48000.0, 120.0, 0, 8.0, 4.0, 6.0);
        // punch 4..6 beats = frames 96000..144000; first pass from beat 8 (frames 192000): nothing inside
        let t = s.deliver_pass(&pass(192000, 48000, 0, 1, 48000), &p);
        assert!(t.is_empty());
        assert_eq!(
            s.warnings,
            ["\"Vox Take 1.wav\" has nothing inside the punch range; the file was kept."]
        );
        // a second pass from beat 0 (a loop / seek) is cut to the range
        let t = s.deliver_pass(&pass(0, 288000, 0, 1, 288000), &p);
        assert_eq!(t.len(), 1);
        assert_eq!((t[0].start_beats, t[0].length_beats), (4.0, 2.0));
        assert!((t[0].offset_seconds - 2.0).abs() < 1e-12);
    }

    #[test]
    fn what_goes_wrong_is_said_in_the_original_words() {
        let mut p = project();
        let mut s = RecordingSession::new(48000.0, 120.0, 0, 0.0, -1.0, -1.0);
        let mut ps = pass(0, 48000, 4800, 1, 48000);
        ps.files[0].error = "disk full".into();
        ps.files.push(RecordedFile {
            track_id: 7,
            file: PathBuf::from("/r/Gone Take 1.wav"),
            channels: 1,
            frames: 48000,
            peak: 0.1,
            error: String::new(),
        });
        s.deliver_pass(&ps, &p);
        assert_eq!(s.warnings[0], "\"Vox Take 1.wav\": disk full");
        assert_eq!(
            s.warnings[1],
            "\"Gone Take 1.wav\" was kept on disk: its track was deleted while recording."
        );
        assert_eq!(
            s.warnings[2],
            "0.10 s of audio could not be written in time (the disk was too slow) and were replaced by silence."
        );
        // a midi track is not a place for audio either
        p.tracks[0].kind = TrackKind::Midi;
        let mut s2 = RecordingSession::new(48000.0, 120.0, 0, 0.0, -1.0, -1.0);
        assert!(s2.deliver_pass(&pass(0, 100, 0, 1, 100), &p).is_empty());
        assert!(s2.warnings[0].contains("track was deleted"));
    }

    #[test]
    fn the_finished_message_counts_takes_and_lists_the_warnings() {
        let p = project();
        let mut s = RecordingSession::new(48000.0, 120.0, 0, 0.0, -1.0, -1.0);
        assert_eq!(
            s.finished_text(Path::new("/rec")),
            "Recording finished - nothing was recorded."
        );
        s.deliver_pass(&pass(0, 48000, 0, 1, 48000), &p);
        assert_eq!(
            s.finished_text(Path::new("/rec")),
            "Recorded 1 take to /rec."
        );
        s.takes = 2;
        s.mark_device_lost();
        assert_eq!(
            s.finished_text(Path::new("/rec")),
            "Recorded 2 takes to /rec. Recording stopped because the audio device stopped or changed."
        );
    }

    #[test]
    fn the_live_view_is_drawn_from_where_the_clip_will_start() {
        let s = RecordingSession::new(48000.0, 120.0, 480, 2.0, -1.0, -1.0);
        assert_eq!(s.live(&LiveView::default()), LiveRecording::default());
        let view = LiveView {
            active: true,
            start_frame: 48000,
            frames: 1024,
            track_ids: vec![1],
            peaks: vec![vec![0.1, 0.2]],
        };
        let l = s.live(&view);
        assert!(l.active);
        assert!((l.start_beats - frames_to_beats(48000 - 480, 120.0, 48000.0)).abs() < 1e-12);
        assert_eq!(l.visible_from, 2.0);
        assert_eq!(l.visible_to, -1.0);
        assert_eq!(l.peaks[&1], vec![0.1, 0.2]);
        assert!((l.beats_per_peak - frames_to_beats(256, 120.0, 48000.0)).abs() < 1e-12);
        let s = RecordingSession::new(48000.0, 120.0, 0, 0.0, 4.0, 6.0);
        assert_eq!(s.live(&view).visible_to, 6.0);
    }
}
