//! Streaming WAV writer for recording: the header is written first with empty sizes, `flush_header` patches the
//! current sizes in while writing continues (a crash keeps everything written so far as a valid file) and `finish`
//! patches the final sizes. Port of the JUCE `WavWriter` open / write / flushHeader / finish / abort.
//! 16/24/32-bit PCM and 32-bit float, 1..=2 channels (what the recorder needs). No dither.

use crate::{quantize, SampleFormat};
use std::fs::File;
use std::io::{Seek, SeekFrom, Write};
use std::path::Path;

const HEADER_BYTES: u64 = 44;
const RIFF_SIZE_AT: u64 = 4;
const DATA_SIZE_AT: u64 = 40;

pub struct WavStreamWriter {
    file: Option<File>,
    channels: usize,
    format: SampleFormat,
    frames: u64,
    peak: f32,
    invalid: u64,
    error: String,
    bytes: Vec<u8>,
}

impl WavStreamWriter {
    /// Creates the file (never truncating an existing one is the caller's job: `create_new` refuses to overwrite).
    pub fn open(
        path: &Path,
        channels: usize,
        sample_rate: u32,
        format: SampleFormat,
    ) -> Result<WavStreamWriter, String> {
        if !(1..=2).contains(&channels) || sample_rate == 0 {
            return Err("unsupported channel count or sample rate".into());
        }
        let mut file = std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(path)
            .map_err(|e| e.to_string())?;
        let bps = format.bytes_per_sample();
        let tag: u16 = if format == SampleFormat::Float32 {
            3
        } else {
            1
        };
        let mut h = Vec::with_capacity(HEADER_BYTES as usize);
        h.extend_from_slice(b"RIFF");
        h.extend_from_slice(&36u32.to_le_bytes());
        h.extend_from_slice(b"WAVEfmt ");
        h.extend_from_slice(&16u32.to_le_bytes());
        h.extend_from_slice(&tag.to_le_bytes());
        h.extend_from_slice(&(channels as u16).to_le_bytes());
        h.extend_from_slice(&sample_rate.to_le_bytes());
        h.extend_from_slice(&(sample_rate * (channels * bps) as u32).to_le_bytes());
        h.extend_from_slice(&((channels * bps) as u16).to_le_bytes());
        h.extend_from_slice(&((bps * 8) as u16).to_le_bytes());
        h.extend_from_slice(b"data");
        h.extend_from_slice(&0u32.to_le_bytes());
        file.write_all(&h).map_err(|e| e.to_string())?;
        Ok(WavStreamWriter {
            file: Some(file),
            channels,
            format,
            frames: 0,
            peak: 0.0,
            invalid: 0,
            error: String::new(),
            bytes: Vec::new(),
        })
    }

    /// Appends `frames` frames; `planar[c][..frames]` is channel c. False = I/O error (see `error`).
    pub fn write(&mut self, planar: &[&[f32]], frames: usize) -> bool {
        if planar.len() < self.channels || planar.iter().any(|c| c.len() < frames) {
            return self.fail("write called with too few channels or frames");
        }
        let bps = self.format.bytes_per_sample();
        self.bytes.clear();
        self.bytes.reserve(frames * self.channels * bps);
        for i in 0..frames {
            for c in planar.iter().take(self.channels) {
                let x = c[i];
                if x.is_finite() {
                    self.peak = self.peak.max(x.abs());
                } else {
                    self.invalid += 1;
                }
                match self.format {
                    SampleFormat::Float32 => {
                        let v = if x.is_finite() { x } else { 0.0 };
                        self.bytes.extend_from_slice(&v.to_le_bytes());
                    }
                    f => {
                        let q = quantize(x, f, None);
                        self.bytes.extend_from_slice(&q.to_le_bytes()[..bps]);
                    }
                }
            }
        }
        let Some(file) = self.file.as_mut() else {
            return self.fail("the file is closed");
        };
        if let Err(e) = file.write_all(&self.bytes) {
            let m = e.to_string();
            return self.fail(&m);
        }
        self.frames += frames as u64;
        true
    }

    fn data_bytes(&self) -> u64 {
        self.frames * (self.channels * self.format.bytes_per_sample()) as u64
    }

    fn patch(&mut self, riff: u64, data: u64) -> bool {
        let Some(file) = self.file.as_mut() else {
            return self.fail("the file is closed");
        };
        let r = (|| -> std::io::Result<()> {
            file.seek(SeekFrom::Start(RIFF_SIZE_AT))?;
            file.write_all(&(riff as u32).to_le_bytes())?;
            file.seek(SeekFrom::Start(DATA_SIZE_AT))?;
            file.write_all(&(data as u32).to_le_bytes())?;
            file.seek(SeekFrom::End(0))?;
            Ok(())
        })();
        match r {
            Ok(()) => true,
            Err(e) => {
                let m = e.to_string();
                self.fail(&m)
            }
        }
    }

    /// Writes the sizes written so far into the header and keeps the file open for more audio.
    pub fn flush_header(&mut self) -> bool {
        let d = self.data_bytes();
        self.patch(36 + d, d)
    }

    /// Final sizes (a pad byte after an odd data chunk), then closes. False = I/O error.
    pub fn finish(&mut self) -> bool {
        let d = self.data_bytes();
        let pad = d & 1;
        if pad == 1 {
            let wrote = match self.file.as_mut() {
                Some(f) => f.write_all(&[0]).is_ok(),
                None => false,
            };
            if !wrote {
                return self.fail("could not pad the data chunk");
            }
        }
        let ok = self.patch(36 + d + pad, d);
        self.file = None;
        ok
    }

    /// Closes without finishing (the caller deletes the file).
    pub fn abort(&mut self) {
        self.file = None;
    }

    pub fn is_open(&self) -> bool {
        self.file.is_some()
    }
    pub fn error(&self) -> &str {
        &self.error
    }
    pub fn frames_written(&self) -> u64 {
        self.frames
    }
    /// Largest |sample| written (finite samples only).
    pub fn peak(&self) -> f32 {
        self.peak
    }
    /// NaN / Inf samples replaced by 0.
    pub fn invalid_samples(&self) -> u64 {
        self.invalid
    }
    fn fail(&mut self, m: &str) -> bool {
        self.error = m.to_string();
        false
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn dir(tag: &str) -> std::path::PathBuf {
        let d = std::env::temp_dir().join(format!("yamaar-wavstream-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    #[test]
    fn finished_file_is_read_back_by_the_whole_file_reader() {
        let d = dir("a");
        let p = d.join("a.wav");
        let mut w = WavStreamWriter::open(&p, 2, 48000, SampleFormat::Pcm24).unwrap();
        let l: Vec<f32> = (0..100).map(|i| i as f32 / 200.0).collect();
        let r: Vec<f32> = l.iter().map(|x| -x).collect();
        assert!(w.write(&[&l, &r], 100));
        assert!(w.finish());
        assert_eq!(w.frames_written(), 100);
        let b = crate::wav::read(&std::fs::read(&p).unwrap()).unwrap();
        assert_eq!(b.frames(), 100);
        assert!((b.channels[0][50] - 0.25).abs() < 1e-6);
        assert!((b.channels[1][50] + 0.25).abs() < 1e-6);
        let _ = std::fs::remove_dir_all(d);
    }

    #[test]
    fn flushed_header_makes_an_open_file_valid() {
        let d = dir("b");
        let p = d.join("b.wav");
        let mut w = WavStreamWriter::open(&p, 1, 44100, SampleFormat::Pcm16).unwrap();
        let x = vec![0.5f32; 64];
        assert!(w.write(&[&x], 64));
        assert!(w.flush_header());
        // still open: a second write after the flush keeps the file consistent
        assert!(w.write(&[&x], 64));
        let mid = crate::wav::read(&std::fs::read(&p).unwrap()).unwrap();
        assert_eq!(mid.frames(), 64);
        assert!(w.flush_header() && w.finish());
        let end = crate::wav::read(&std::fs::read(&p).unwrap()).unwrap();
        assert_eq!(end.frames(), 128);
        let _ = std::fs::remove_dir_all(d);
    }

    #[test]
    fn odd_data_is_padded_and_the_riff_size_matches_the_file() {
        let d = dir("c");
        let p = d.join("c.wav");
        let mut w = WavStreamWriter::open(&p, 1, 48000, SampleFormat::Pcm24).unwrap();
        assert!(w.write(&[&[0.1f32; 3]], 3)); // 9 data bytes: odd
        assert!(w.finish());
        let b = std::fs::read(&p).unwrap();
        let riff = u32::from_le_bytes([b[4], b[5], b[6], b[7]]) as usize;
        assert_eq!(riff + 8, b.len());
        assert_eq!(b.len() % 2, 0);
        let _ = std::fs::remove_dir_all(d);
    }

    #[test]
    fn never_overwrites_and_counts_peak_and_invalid_samples() {
        let d = dir("d");
        let p = d.join("d.wav");
        let mut w = WavStreamWriter::open(&p, 1, 48000, SampleFormat::Float32).unwrap();
        assert!(WavStreamWriter::open(&p, 1, 48000, SampleFormat::Float32).is_err());
        assert!(w.write(&[&[0.25, -0.75, f32::NAN, f32::INFINITY]], 4));
        assert_eq!(w.peak(), 0.75);
        assert_eq!(w.invalid_samples(), 2);
        assert!(w.finish());
        assert!(!w.is_open());
        assert!(!w.write(&[&[0.0]], 1)); // closed
        assert!(!w.error().is_empty());
        let _ = std::fs::remove_dir_all(d);
    }

    #[test]
    fn bad_formats_are_refused() {
        let d = dir("e");
        assert!(WavStreamWriter::open(&d.join("x.wav"), 3, 48000, SampleFormat::Pcm16).is_err());
        assert!(WavStreamWriter::open(&d.join("y.wav"), 1, 0, SampleFormat::Pcm16).is_err());
        let _ = std::fs::remove_dir_all(d);
    }
}
