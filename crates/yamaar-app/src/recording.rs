//! One recording as the app runs it: opens the chosen input, feeds the recorder, and when the recorder is done turns the
//! passes into takes for the project (`yamaar_engine::recorder::session` decides what a pass means). The shell only
//! starts it, stops it and asks `poll` whether it is finished.

use crate::device_host::DeviceHost;
use crate::recording_input::TransportProbe;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use yamaar_audio_io::{InputStream, MonitorRing, TransportHandle, TransportState};
use yamaar_engine::recorder::session::{
    recording_inputs, recording_latency, LiveRecording, RecordingSession,
};
use yamaar_engine::recorder::Recorder;
use yamaar_media::SampleFormat;
use yamaar_model::{Project, RecordedTake};

/// Where a project's recordings go: `Recordings/<project id>` next to the project file (the original: in the projects
/// folder); a project that was never saved uses the system's temporary folder.
pub fn recordings_folder(project_file: Option<&Path>, project_id: &str) -> PathBuf {
    let base = project_file
        .and_then(Path::parent)
        .map(Path::to_path_buf)
        .unwrap_or_else(|| std::env::temp_dir().join("YamAarStudio"));
    let legal: String = project_id
        .chars()
        .filter(|c| !c.is_control() && !"\"#@,;:<>*^|?\\/".contains(*c))
        .collect();
    base.join("Recordings").join(legal)
}

/// The transport position for each captured chunk. Capture and playback are two streams, so the transport's own
/// position moves in output-period steps and would make the recorder see a jump at every chunk. This counts the captured
/// frames instead (contiguous) and only follows the transport again when it is more than `tolerance` frames away (a seek,
/// a loop wrap, a start): the recorder then begins a new pass, as it should.
pub struct ContinuousPosition {
    tolerance: i64,
    expected: Option<i64>,
}

impl ContinuousPosition {
    pub fn new(tolerance: i64) -> ContinuousPosition {
        ContinuousPosition {
            tolerance,
            expected: None,
        }
    }

    /// `transport` = where the transport is now; returns (position of the chunk's first frame, rolling).
    pub fn next(&mut self, transport: i64, rolling: bool, frames: usize) -> (i64, bool) {
        if !rolling {
            self.expected = None;
            return (transport, false);
        }
        let at = match self.expected {
            Some(e) if (transport - e).abs() <= self.tolerance => e,
            _ => transport,
        };
        self.expected = Some(at + frames as i64);
        (at, true)
    }
}

/// What a finished recording gives back.
pub struct Finished {
    pub takes: Vec<RecordedTake>,
    /// The status line text (and the warnings, if any).
    pub text: String,
}

/// Where and how a recording starts.
pub struct StartAt {
    /// Where the takes begin (the playhead).
    pub from_beats: f64,
    /// Punch in / out in beats (the loop range): only that range becomes the clips.
    pub punch: Option<(f64, f64)>,
    /// The ring that carries the monitored input to the playback stream, if a track monitors.
    pub monitor: Option<Arc<MonitorRing>>,
}

pub struct Recording {
    recorder: Arc<Recorder>,
    /// `None` once the recording was ended by [`Recording::end`].
    stream: Option<Box<dyn InputStream>>,
    /// The input it was started on. It records from this one or not at all.
    input: String,
    session: RecordingSession,
    folder: PathBuf,
    takes: Vec<RecordedTake>,
}

impl Recording {
    /// Starts capturing for every armed audio track. `from_beats` = where the transport is. The transport is what the
    /// capture position is read from; the caller starts it. Err = the message for the user, nothing was started.
    pub fn start(
        devices: &DeviceHost,
        transport: TransportHandle,
        project: &Project,
        folder: PathBuf,
        at: StartAt,
    ) -> Result<Recording, String> {
        let StartAt {
            from_beats,
            punch,
            monitor,
        } = at;
        let resolved = devices.audio.resolve();
        let input = resolved.input.clone().unwrap_or_default();
        let cfg = devices.capture_config(&resolved);
        let num_inputs = cfg.channels as usize;
        let (inputs, warnings) = recording_inputs(project, num_inputs, &folder)?;
        if let Some((_, out)) = punch {
            if from_beats >= out {
                return Err("Punch recording: the playhead is after the punch-out point (loop end). Move it before the loop range.".into());
            }
        }
        let recorder = Arc::new(Recorder::new());
        recorder.set_free_space_source(yamaar_audio_io::disk_space::available_bytes);
        recorder.start(
            &inputs,
            num_inputs,
            cfg.sample_rate as f64,
            SampleFormat::Pcm24,
        )?;
        let probe_transport = transport.clone();
        let mut position = ContinuousPosition::new(cfg.sample_rate as i64 / 4);
        let probe: TransportProbe = Box::new(move |frames| {
            position.next(
                probe_transport.audible_position(),
                probe_transport.state() == TransportState::Playing,
                frames,
            )
        });
        let mut stream = match devices.open_capture_with(recorder.clone(), probe, monitor) {
            Ok(s) => s,
            Err(e) => {
                recorder.audio_stopped();
                return Err(e);
            }
        };
        if let Err(e) = stream.start() {
            recorder.audio_stopped();
            return Err(e.to_string());
        }
        let latency = recording_latency(
            devices.record_offset() as i64,
            stream.latency_frames() as i64,
            transport.latency_frames() as i64,
            0,
        );
        let mut session = RecordingSession::in_song(
            cfg.sample_rate as f64,
            yamaar_model::tempo::Clock::of(project),
            latency,
            from_beats,
            punch.unwrap_or((-1.0, -1.0)),
        );
        session.warnings = warnings;
        Ok(Recording {
            recorder,
            stream: Some(stream),
            input,
            session,
            folder,
            takes: Vec::new(),
        })
    }

    /// Input latency in frames as the capture device last reported it (0 = not known yet).
    pub fn input_latency_frames(&self) -> u32 {
        self.stream.as_ref().map_or(0, |s| s.latency_frames())
    }

    /// The input the recording was started on.
    pub fn input(&self) -> &str {
        &self.input
    }

    /// The device the stream is on now (as far as it says) and the interface it goes through; `None` when it is closed.
    pub fn capture(&self) -> Option<(String, &'static str)> {
        let s = self.stream.as_ref()?;
        Some((
            s.device_id().unwrap_or_else(|| self.input.clone()),
            s.driver(),
        ))
    }

    /// Ends the recording now because of its devices: the input is closed first, so nothing more can arrive, and what was
    /// recorded until now is kept. `why` is a sentence for the status line. `poll` reports when the files are written.
    pub fn end(&mut self, why: String) {
        if let Some(s) = self.stream.take() {
            // joins the capture thread
            drop(s);
            self.session.warnings.insert(0, why);
            self.recorder.audio_stopped();
        }
    }

    /// What to draw while recording (the growing waveform per track); `None` before the first audio arrives.
    pub fn live(&self) -> Option<LiveRecording> {
        let l = self.session.live(&self.recorder.live_view());
        l.active.then_some(l)
    }

    /// Asks the capture to end; `poll` reports when the files are written.
    pub fn stop(&self) {
        self.recorder.request_stop();
    }

    /// Call often (the shell does it every frame). Some(..) once everything is written and the input is closed.
    pub fn poll(&mut self, project: &Project) -> Option<Finished> {
        if let Some(e) = self.stream.as_mut().and_then(|s| s.take_error()) {
            self.session.mark_device_lost();
            self.end(format!("The input failed: {e}."));
        }
        for pass in self.recorder.take_finished_passes() {
            let takes = self.session.deliver_pass(&pass, project);
            self.takes.extend(takes);
        }
        if self.recorder.is_busy() {
            return None;
        }
        self.stream = None;
        Some(Finished {
            takes: std::mem::take(&mut self.takes),
            text: self.session.finished_text(&self.folder),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn chunks_are_contiguous_while_the_transport_stays_near() {
        let mut p = ContinuousPosition::new(1000);
        assert_eq!(p.next(0, true, 512), (0, true));
        assert_eq!(p.next(512, true, 512), (512, true));
        // the transport reports a coarser position: still our own count
        assert_eq!(p.next(1500, true, 512), (1024, true));
        assert_eq!(p.next(1500, true, 512), (1536, true));
    }

    #[test]
    fn a_jump_or_a_stop_follows_the_transport_again() {
        let mut p = ContinuousPosition::new(1000);
        p.next(0, true, 512);
        assert_eq!(
            p.next(90_000, true, 512),
            (90_000, true),
            "seek / loop wrap"
        );
        assert_eq!(p.next(90_100, false, 512), (90_100, false));
        assert_eq!(
            p.next(200, true, 512),
            (200, true),
            "rolling again starts at the transport"
        );
    }
}
