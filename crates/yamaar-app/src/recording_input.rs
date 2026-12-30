//! Carries the audio a capture stream delivers (interleaved) to the [`Recorder`] (planar). The only job of this
//! adapter: de-interleave into buffers that were allocated before the stream started, ask where the transport is for
//! this chunk, and call `Recorder::capture`. It runs on the capture thread: no allocation, no lock, no logging.

use std::sync::Arc;
use yamaar_audio_io::{InputCallback, MonitorRing};
use yamaar_engine::recorder::Recorder;

/// Where the transport is for the next `frames` captured frames: `(transport frame of the first one, rolling)`.
/// Called once per chunk, on the capture thread (it must not block).
pub type TransportProbe = Box<dyn FnMut(usize) -> (i64, bool) + Send>;

const MAX_CHANNELS: usize = 32;

pub struct RecorderFeed {
    recorder: Arc<Recorder>,
    transport: TransportProbe,
    planar: Vec<Vec<f32>>,
    /// Input monitoring: every captured chunk is also handed to the playback stream through this ring.
    monitor: Option<Arc<MonitorRing>>,
}

impl RecorderFeed {
    /// `max_frames` = the largest period the stream will deliver (longer ones are split, never reallocated).
    pub fn new(
        recorder: Arc<Recorder>,
        transport: TransportProbe,
        channels: usize,
        max_frames: usize,
    ) -> RecorderFeed {
        RecorderFeed {
            recorder,
            transport,
            planar: vec![vec![0.0; max_frames.max(1)]; channels.min(MAX_CHANNELS)],
            monitor: None,
        }
    }

    /// Also feeds the chunks to the playback stream (input monitoring).
    pub fn with_monitor(mut self, ring: Arc<MonitorRing>) -> RecorderFeed {
        self.monitor = Some(ring);
        self
    }
}

impl InputCallback for RecorderFeed {
    fn process(&mut self, input: &[f32], channels: usize) {
        if let Some(ring) = &self.monitor {
            ring.push(input, channels);
        }
        let channels = channels.min(self.planar.len());
        if channels == 0 {
            return;
        }
        let stride = input.len() / channels.max(1);
        let cap = self.planar[0].len();
        let mut done = 0;
        while done < stride {
            let n = (stride - done).min(cap);
            for (c, plane) in self.planar.iter_mut().enumerate().take(channels) {
                for i in 0..n {
                    plane[i] = input[(done + i) * channels + c];
                }
            }
            let (pos, rolling) = (self.transport)(n);
            let mut refs: [&[f32]; MAX_CHANNELS] = [&[]; MAX_CHANNELS];
            for (r, plane) in refs.iter_mut().zip(&self.planar).take(channels) {
                *r = &plane[..n];
            }
            self.recorder.capture(&refs[..channels], 0, n, pos, rolling);
            done += n;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{Duration, Instant};
    use yamaar_engine::recorder::RecordInput;
    use yamaar_media::SampleFormat;

    fn dir(tag: &str) -> std::path::PathBuf {
        let d = std::env::temp_dir().join(format!("yamaar-feed-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        d
    }

    /// A transport that runs from `start`, advancing by the chunk it is asked about.
    fn running_from(start: i64) -> TransportProbe {
        let mut pos = start;
        Box::new(move |n| {
            let p = pos;
            pos += n as i64;
            (p, true)
        })
    }

    fn finish(rec: &Recorder) {
        rec.request_stop();
        rec.capture(&[], 0, 0, 0, false);
        let end = Instant::now() + Duration::from_secs(10);
        while rec.is_busy() && Instant::now() < end {
            std::thread::sleep(Duration::from_millis(2));
        }
        assert!(!rec.is_busy());
    }

    #[test]
    fn interleaved_stereo_arrives_as_the_right_channels_in_order() {
        let d = dir("a");
        let rec = Arc::new(Recorder::new());
        let input = RecordInput {
            track_id: 1,
            left: 0,
            right: Some(1),
            folder: d.clone(),
            base_name: "S".into(),
        };
        rec.start(&[input], 2, 48000.0, SampleFormat::Float32)
            .unwrap();
        let mut feed = RecorderFeed::new(rec.clone(), running_from(1000), 2, 64);
        // 3 periods of 64 frames: left = frame index, right = minus that
        let mut next = 0;
        for _ in 0..3 {
            let mut buf = Vec::new();
            for _ in 0..64 {
                buf.push(next as f32 / 1000.0);
                buf.push(-(next as f32) / 1000.0);
                next += 1;
            }
            feed.process(&buf, 2);
        }
        finish(&rec);
        let passes = rec.take_finished_passes();
        assert_eq!(passes.len(), 1);
        assert_eq!((passes[0].start_frame, passes[0].frames), (1000, 192));
        let w = yamaar_media::wav::read(&std::fs::read(&passes[0].files[0].file).unwrap()).unwrap();
        assert_eq!(w.frames(), 192);
        assert!((w.channels[0][100] - 0.1).abs() < 1e-6);
        assert!((w.channels[1][100] + 0.1).abs() < 1e-6);
        let _ = std::fs::remove_dir_all(d);
    }

    #[test]
    fn a_period_longer_than_the_buffers_is_split_without_losing_a_frame() {
        let d = dir("b");
        let rec = Arc::new(Recorder::new());
        let input = RecordInput {
            track_id: 1,
            left: 0,
            right: None,
            folder: d.clone(),
            base_name: "M".into(),
        };
        rec.start(&[input], 1, 48000.0, SampleFormat::Float32)
            .unwrap();
        let mut feed = RecorderFeed::new(rec.clone(), running_from(0), 1, 50);
        let buf: Vec<f32> = (0..170).map(|i| i as f32 / 1000.0).collect();
        feed.process(&buf, 1);
        finish(&rec);
        let passes = rec.take_finished_passes();
        assert_eq!(passes.len(), 1, "split chunks are contiguous: one take");
        assert_eq!(passes[0].frames, 170);
        let w = yamaar_media::wav::read(&std::fs::read(&passes[0].files[0].file).unwrap()).unwrap();
        assert!((w.channels[0][169] - 0.169).abs() < 1e-6);
        let _ = std::fs::remove_dir_all(d);
    }

    #[test]
    fn a_monitoring_feed_hands_every_chunk_to_the_ring_even_when_not_recording() {
        let ring = MonitorRing::new(256);
        ring.set_prefill(1);
        let mut feed =
            RecorderFeed::new(Arc::new(Recorder::new()), Box::new(|_| (0, false)), 2, 64)
                .with_monitor(ring.clone());
        feed.process(&[0.25, -0.25, 0.5, -0.5], 2);
        let (mut l, mut r) = ([0.0f32; 2], [0.0f32; 2]);
        ring.pop(&mut l, &mut r);
        assert_eq!((l, r), ([0.25, 0.5], [-0.25, -0.5]));
    }

    #[test]
    fn a_stopped_transport_records_nothing() {
        let rec = Arc::new(Recorder::new());
        let mut feed = RecorderFeed::new(rec, Box::new(|_| (0, false)), 2, 64);
        feed.process(&[0.5; 128], 2); // nothing capturing: must simply return
    }
}
