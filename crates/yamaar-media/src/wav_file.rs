//! Random-access WAV reader over a file on disk: the header is parsed once, then any frame range is read with a seek and
//! one bounded read. Nothing but the requested block is ever held in memory (used for long-file streaming).
//!
//! Decoding is the same arithmetic as [`crate::wav::read`] (a test compares the two bit for bit), and the same formats are
//! accepted: PCM 8/16/24/32-bit, IEEE float 32/64, plain or `WAVE_FORMAT_EXTENSIBLE`.
use std::fs::File;
use std::io::{Read, Seek, SeekFrom};
use std::path::Path;
use yamaar_core::{YamAarError, YamAarResult};

const WAVE_FORMAT_PCM: u16 = 1;
const WAVE_FORMAT_FLOAT: u16 = 3;
const WAVE_FORMAT_EXTENSIBLE: u16 = 0xFFFE;

fn bad(m: &str) -> YamAarError {
    YamAarError::Invalid(format!("WAV: {m}"))
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Enc {
    Pcm8,
    Pcm16,
    Pcm24,
    Pcm32,
    F32,
    F64,
}

/// An open WAV file positioned by frame.
pub struct WavFileReader {
    file: File,
    data_start: u64,
    frames: usize,
    channels: usize,
    rate: u32,
    enc: Enc,
    bytes_per: usize,
    /// File frame the OS cursor is at, so sequential reads skip the seek.
    cursor: Option<u64>,
    buf: Vec<u8>,
}

impl WavFileReader {
    /// Parse the header of `path`. Reads a few dozen bytes per chunk header, never the sample data.
    pub fn open(path: &Path) -> YamAarResult<WavFileReader> {
        let mut file = File::open(path)
            .map_err(|e| YamAarError::Invalid(format!("WAV: {}: {e}", path.display())))?;
        let file_len = file
            .metadata()
            .map_err(|e| bad(&format!("cannot stat file: {e}")))?
            .len();
        let mut head = [0u8; 12];
        file.read_exact(&mut head)
            .map_err(|_| bad("not a RIFF/WAVE file"))?;
        if &head[0..4] != b"RIFF" || &head[8..12] != b"WAVE" {
            return Err(bad("not a RIFF/WAVE file"));
        }
        let (mut fmt_tag, mut channels, mut rate, mut bits) = (0u16, 0usize, 0u32, 0u16);
        let mut have_fmt = false;
        let mut data: Option<(u64, u64)> = None; // (start, length in bytes)
        let mut pos = 12u64;
        while pos + 8 <= file_len {
            file.seek(SeekFrom::Start(pos))
                .map_err(|e| bad(&format!("seek failed: {e}")))?;
            let mut ch = [0u8; 8];
            file.read_exact(&mut ch)
                .map_err(|_| bad("truncated chunk header"))?;
            let id = [ch[0], ch[1], ch[2], ch[3]];
            let size = u32::from_le_bytes([ch[4], ch[5], ch[6], ch[7]]) as u64;
            let body = pos + 8;
            let end = body + size;
            let avail_end = end.min(file_len);
            if &id == b"fmt " {
                if avail_end - body < 16 {
                    return Err(bad("fmt chunk too short"));
                }
                let mut f = vec![0u8; ((avail_end - body) as usize).min(40)];
                file.read_exact(&mut f)
                    .map_err(|_| bad("truncated fmt chunk"))?;
                fmt_tag = u16::from_le_bytes([f[0], f[1]]);
                channels = u16::from_le_bytes([f[2], f[3]]) as usize;
                rate = u32::from_le_bytes([f[4], f[5], f[6], f[7]]);
                bits = u16::from_le_bytes([f[14], f[15]]);
                if fmt_tag == WAVE_FORMAT_EXTENSIBLE {
                    if f.len() < 26 {
                        return Err(bad("extensible fmt chunk too short"));
                    }
                    fmt_tag = u16::from_le_bytes([f[24], f[25]]);
                }
                have_fmt = true;
            } else if &id == b"data" {
                data = Some((body, avail_end - body)); // a truncated data chunk is read as far as it goes
            }
            if end > file_len {
                break;
            }
            pos = end + (size & 1);
        }
        if !have_fmt {
            return Err(bad("no fmt chunk"));
        }
        let (data_start, data_len) = data.ok_or_else(|| bad("no data chunk"))?;
        if channels == 0 || channels > 8 || rate == 0 {
            return Err(bad("unsupported channel count or sample rate"));
        }
        let enc = match (fmt_tag, bits) {
            (WAVE_FORMAT_PCM, 8) => Enc::Pcm8,
            (WAVE_FORMAT_PCM, 16) => Enc::Pcm16,
            (WAVE_FORMAT_PCM, 24) => Enc::Pcm24,
            (WAVE_FORMAT_PCM, 32) => Enc::Pcm32,
            (WAVE_FORMAT_FLOAT, 32) => Enc::F32,
            (WAVE_FORMAT_FLOAT, 64) => Enc::F64,
            _ => {
                return Err(YamAarError::Unsupported(format!(
                    "WAV format tag {fmt_tag} with {bits} bits"
                )))
            }
        };
        let bytes_per = (bits as usize).div_ceil(8);
        let frames = (data_len / (bytes_per as u64 * channels as u64)) as usize;
        Ok(WavFileReader {
            file,
            data_start,
            frames,
            channels,
            rate,
            enc,
            bytes_per,
            cursor: None,
            buf: Vec::new(),
        })
    }

    pub fn frames(&self) -> usize {
        self.frames
    }
    pub fn sample_rate(&self) -> u32 {
        self.rate
    }
    pub fn channels(&self) -> usize {
        self.channels
    }

    /// Read frames `[start, start + out_l.len())` as a stereo pair: left = channel 0, right = the second channel (the first
    /// again for mono) — the same pairing the mixer uses for an in-memory buffer. Returns the frames delivered, which is
    /// fewer than asked only at the end of the data or when the file is shorter than its header says. Allocates only to
    /// grow its read buffer (never call from the audio thread).
    pub fn read_stereo(
        &mut self,
        start: usize,
        out_l: &mut [f32],
        out_r: &mut [f32],
    ) -> YamAarResult<usize> {
        let want = out_l.len().min(out_r.len());
        if start >= self.frames || want == 0 {
            return Ok(0);
        }
        let n = want.min(self.frames - start);
        let bpf = self.bytes_per * self.channels;
        if self.buf.len() < n * bpf {
            self.buf.resize(n * bpf, 0);
        }
        if self.cursor != Some(start as u64) {
            self.file
                .seek(SeekFrom::Start(self.data_start + start as u64 * bpf as u64))
                .map_err(|e| bad(&format!("seek failed: {e}")))?;
        }
        let mut got = 0usize;
        while got < n * bpf {
            match self.file.read(&mut self.buf[got..n * bpf]) {
                Ok(0) => break,
                Ok(k) => got += k,
                Err(e) if e.kind() == std::io::ErrorKind::Interrupted => {}
                Err(e) => {
                    self.cursor = None;
                    return Err(bad(&format!("read failed: {e}")));
                }
            }
        }
        let frames = got / bpf;
        self.cursor = Some((start + frames) as u64);
        let right_ch = self.channels.min(2) - 1;
        for f in 0..frames {
            let o = f * bpf;
            out_l[f] = self.sample(o);
            out_r[f] = self.sample(o + right_ch * self.bytes_per);
        }
        Ok(frames)
    }

    fn sample(&self, o: usize) -> f32 {
        let s = &self.buf[o..o + self.bytes_per];
        match self.enc {
            Enc::Pcm8 => (s[0] as f32 - 128.0) / 128.0,
            Enc::Pcm16 => i16::from_le_bytes([s[0], s[1]]) as f32 / 32768.0,
            Enc::Pcm24 => (i32::from_le_bytes([0, s[0], s[1], s[2]]) >> 8) as f32 / 8388608.0,
            Enc::Pcm32 => i32::from_le_bytes([s[0], s[1], s[2], s[3]]) as f32 / 2147483648.0,
            Enc::F32 => f32::from_le_bytes([s[0], s[1], s[2], s[3]]),
            Enc::F64 => f64::from_le_bytes([s[0], s[1], s[2], s[3], s[4], s[5], s[6], s[7]]) as f32,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{wav, AudioBuffer, SampleFormat};
    use std::sync::atomic::{AtomicU32, Ordering};

    fn tmp(name: &str) -> std::path::PathBuf {
        static N: AtomicU32 = AtomicU32::new(0);
        let d = std::env::temp_dir().join(format!(
            "yamaar-wavfile-{}-{}",
            std::process::id(),
            N.fetch_add(1, Ordering::Relaxed)
        ));
        std::fs::create_dir_all(&d).unwrap();
        d.join(name)
    }

    fn pattern(ch: usize, frames: usize) -> AudioBuffer {
        let mut b = AudioBuffer::new(44100, ch, frames);
        for c in 0..ch {
            for f in 0..frames {
                b.channels[c][f] = (((f * 31 + c * 977) % 2001) as f32 - 1000.0) / 1100.0;
            }
        }
        b
    }

    fn fold(b: &AudioBuffer) -> (Vec<f32>, Vec<f32>) {
        (
            b.channels[0].clone(),
            b.channels[b.channels.len().min(2) - 1].clone(),
        )
    }

    #[test]
    fn matches_the_in_memory_decoder_bit_for_bit() {
        for fmt in [
            SampleFormat::Pcm16,
            SampleFormat::Pcm24,
            SampleFormat::Pcm32,
            SampleFormat::Float32,
        ] {
            for ch in [1usize, 2, 3] {
                let path = tmp("a.wav");
                let src = pattern(ch, 5000);
                std::fs::write(&path, wav::write(&src, fmt, None).unwrap()).unwrap();
                let reference = wav::read(&std::fs::read(&path).unwrap()).unwrap();
                let (rl, rr) = fold(&reference);
                let mut r = WavFileReader::open(&path).unwrap();
                assert_eq!(
                    (r.frames(), r.sample_rate(), r.channels()),
                    (5000, 44100, ch)
                );
                // out-of-order blocks of odd sizes, including a re-read and a seek backwards
                for (start, n) in [
                    (0usize, 1000usize),
                    (1000, 777),
                    (4000, 1000),
                    (10, 90),
                    (4999, 1),
                ] {
                    let (mut l, mut rr2) = (vec![9.0; n], vec![9.0; n]);
                    let got = r.read_stereo(start, &mut l, &mut rr2).unwrap();
                    assert_eq!(got, n.min(5000 - start));
                    assert_eq!(&l[..got], &rl[start..start + got], "{fmt:?} ch={ch}");
                    assert_eq!(&rr2[..got], &rr[start..start + got], "{fmt:?} ch={ch}");
                }
                // past the end
                let (mut l, mut rr2) = (vec![0.0; 8], vec![0.0; 8]);
                assert_eq!(r.read_stereo(5000, &mut l, &mut rr2).unwrap(), 0);
                assert_eq!(r.read_stereo(4996, &mut l, &mut rr2).unwrap(), 4);
            }
        }
    }

    #[test]
    fn foreign_layout_extra_chunk_odd_padding_and_8_bit() {
        // RIFF, an odd-sized "junk" chunk (padded), fmt (PCM 8-bit mono), data of 3 frames
        let mut v = Vec::new();
        v.extend_from_slice(b"RIFF");
        v.extend_from_slice(&0u32.to_le_bytes());
        v.extend_from_slice(b"WAVE");
        v.extend_from_slice(b"junk");
        v.extend_from_slice(&3u32.to_le_bytes());
        v.extend_from_slice(&[1, 2, 3, 0]);
        v.extend_from_slice(b"fmt ");
        v.extend_from_slice(&16u32.to_le_bytes());
        v.extend_from_slice(&1u16.to_le_bytes());
        v.extend_from_slice(&1u16.to_le_bytes());
        v.extend_from_slice(&8000u32.to_le_bytes());
        v.extend_from_slice(&8000u32.to_le_bytes());
        v.extend_from_slice(&1u16.to_le_bytes());
        v.extend_from_slice(&8u16.to_le_bytes());
        v.extend_from_slice(b"data");
        v.extend_from_slice(&3u32.to_le_bytes());
        v.extend_from_slice(&[128, 255, 0]);
        let path = tmp("f.wav");
        std::fs::write(&path, &v).unwrap();
        let reference = wav::read(&v).unwrap();
        let mut r = WavFileReader::open(&path).unwrap();
        assert_eq!(r.frames(), 3);
        let (mut l, mut rr) = (vec![0.0; 3], vec![0.0; 3]);
        assert_eq!(r.read_stereo(0, &mut l, &mut rr).unwrap(), 3);
        assert_eq!(l, reference.channels[0]);
        assert_eq!(rr, reference.channels[0]);
    }

    #[test]
    fn truncated_data_chunk_is_read_as_far_as_it_goes() {
        let path = tmp("t.wav");
        let mut bytes = wav::write(&pattern(2, 1000), SampleFormat::Pcm16, None).unwrap();
        bytes.truncate(bytes.len() - 4 * 100); // header still says 1000 frames, 900 are present
        std::fs::write(&path, &bytes).unwrap();
        let reference = wav::read(&bytes).unwrap();
        let mut r = WavFileReader::open(&path).unwrap();
        assert_eq!(r.frames(), reference.frames());
        let (mut l, mut rr) = (vec![0.0; 1000], vec![0.0; 1000]);
        assert_eq!(r.read_stereo(0, &mut l, &mut rr).unwrap(), 900);
    }

    #[test]
    fn rejects_garbage_missing_and_unsupported_without_panicking() {
        assert!(WavFileReader::open(&tmp("missing.wav")).is_err());
        let p = tmp("g.wav");
        std::fs::write(&p, b"RIFFxxxxWAVEfmt ").unwrap();
        assert!(WavFileReader::open(&p).is_err());
        std::fs::write(&p, b"not a wav file at all").unwrap();
        assert!(WavFileReader::open(&p).is_err());
        std::fs::write(&p, b"").unwrap();
        assert!(WavFileReader::open(&p).is_err());
        // 12-bit PCM is refused with the format named
        let mut bytes = wav::write(&pattern(1, 10), SampleFormat::Pcm16, None).unwrap();
        bytes[34] = 12;
        std::fs::write(&p, &bytes).unwrap();
        assert!(WavFileReader::open(&p).is_err());
    }
}
