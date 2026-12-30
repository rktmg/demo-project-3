//! P3 (ME-5): every streamed clip used to start its own thread, and every rebuild started more. Now a fixed pool serves all
//! streams: 100 open streams and repeated rebuilds keep the number of disk-stream threads constant, every stream fills, and
//! closing streams frees the pool's work. Linux reads the thread names from /proc.
use std::sync::Arc;
use yamaar_engine::{stream_pool_stats, FrameSource, StreamConsumer};
use yamaar_media::AudioBuffer;

struct Tone(Arc<AudioBuffer>);
impl FrameSource for Tone {
    fn frames(&self) -> usize {
        self.0.channels[0].len()
    }
    fn sample_rate(&self) -> u32 {
        self.0.sample_rate
    }
    fn read(&mut self, start: usize, l: &mut [f32], r: &mut [f32]) -> Result<usize, String> {
        let n = l.len().min(self.frames().saturating_sub(start));
        l[..n].copy_from_slice(&self.0.channels[0][start..start + n]);
        r[..n].copy_from_slice(&self.0.channels[1][start..start + n]);
        Ok(n)
    }
}

fn stream_threads() -> usize {
    std::fs::read_dir("/proc/self/task")
        .map(|d| {
            d.filter_map(|e| e.ok())
                .filter(|e| {
                    std::fs::read_to_string(e.path().join("comm"))
                        .is_ok_and(|c| c.starts_with("yamaar-disk-str"))
                })
                .count()
        })
        .unwrap_or(0)
}

#[test]
fn a_hundred_streams_and_many_rebuilds_use_a_fixed_number_of_threads() {
    let n = 200_000;
    let tone: Vec<f32> = (0..n).map(|i| (i as f32 * 0.01).sin() * 0.3).collect();
    let buf = Arc::new(AudioBuffer {
        sample_rate: 48000,
        channels: vec![tone.clone(), tone],
    });
    let mut open: Vec<StreamConsumer> = Vec::new();
    for round in 0..3 {
        // a rebuild: the old streams go, new ones come
        for c in open.drain(..) {
            assert!(c.shutdown());
        }
        for _ in 0..100 {
            open.push(StreamConsumer::spawn(
                Box::new(Tone(buf.clone())),
                1000 * round,
            ));
        }
        let (served, pool) = stream_pool_stats();
        assert!((100..=200).contains(&served), "{served} streams served");
        assert_eq!(pool, 4);
        // every stream filled its ring
        for c in open.iter_mut() {
            assert!(c.ready(1024), "a stream did not fill");
            assert!(!c.failed());
        }
        let threads = stream_threads();
        if cfg!(target_os = "linux") {
            assert_eq!(threads, 4, "threads after round {round}");
        }
    }
    for c in open {
        assert!(c.shutdown());
    }
    // closed streams leave the pool
    let end = std::time::Instant::now() + std::time::Duration::from_secs(3);
    while stream_pool_stats().0 > 0 && std::time::Instant::now() < end {
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    assert_eq!(stream_pool_stats().0, 0);
}
