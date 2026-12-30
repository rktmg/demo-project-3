//! Random-access readers for the PCM containers other than WAV (AIFF / AIFF-C, Sun AU, CAF `lpcm`) and one entry point,
//! [`PcmFileReader`], that picks the right reader from the file's own magic bytes. Used for long-file streaming: only the header
//! is parsed on open and only the requested block is read.
//!
//! Decoding is the arithmetic of [`crate::aiff::read`], [`crate::au::read`] and [`crate::caf::read`] (a test compares each with
//! its in-memory decoder bit for bit). Encodings that are not plain linear PCM / IEEE float (mu-law, A-law, ALAC, other AIFF-C
//! compressions) are NOT streamable: `open` returns `Unsupported` and the caller decodes the file in memory as before.
use crate::wav_file::WavFileReader;
use std::fs::File;
use std::io::{Read, Seek, SeekFrom};
use std::path::Path;
use yamaar_core::{YamAarError, YamAarResult};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Kind {
    /// Signed 8-bit.
    I8,
    /// Unsigned 8-bit (offset 128).
    U8,
    I16,
    I24,
    I32,
    F32,
    F64,
}

impl Kind {
    fn bytes(self) -> usize {
        match self {
            Kind::I8 | Kind::U8 => 1,
            Kind::I16 => 2,
            Kind::I24 => 3,
            Kind::I32 | Kind::F32 => 4,
            Kind::F64 => 8,
        }
    }
}

fn bad(fmt: &str, m: &str) -> YamAarError {
    YamAarError::Invalid(format!("{fmt}: {m}"))
}

fn read_at(file: &mut File, pos: u64, n: usize, fmt: &str) -> YamAarResult<Vec<u8>> {
    file.seek(SeekFrom::Start(pos))
        .map_err(|e| bad(fmt, &format!("seek failed: {e}")))?;
    let mut v = vec![0u8; n];
    let mut got = 0;
    while got < n {
        match file.read(&mut v[got..]) {
            Ok(0) => break,
            Ok(k) => got += k,
            Err(e) if e.kind() == std::io::ErrorKind::Interrupted => {}
            Err(e) => return Err(bad(fmt, &format!("read failed: {e}"))),
        }
    }
    v.truncate(got);
    Ok(v)
}

/// A linear-PCM AIFF / AU / CAF file positioned by frame.
pub struct RawPcmReader {
    file: File,
    data_start: u64,
    frames: usize,
    channels: usize,
    rate: u32,
    kind: Kind,
    big_endian: bool,
    cursor: Option<u64>,
    buf: Vec<u8>,
}

impl RawPcmReader {
    fn finish(
        file: File,
        fmt: &str,
        data_start: u64,
        data_len: u64,
        max_frames: Option<usize>,
        channels: usize,
        rate: u32,
        kind: Kind,
        big_endian: bool,
    ) -> YamAarResult<RawPcmReader> {
        if channels == 0 || channels > 8 || rate == 0 {
            return Err(bad(fmt, "unsupported channel count or sample rate"));
        }
        let mut frames = (data_len / (kind.bytes() as u64 * channels as u64)) as usize;
        if let Some(m) = max_frames {
            frames = frames.min(m);
        }
        Ok(RawPcmReader {
            file,
            data_start,
            frames,
            channels,
            rate,
            kind,
            big_endian,
            cursor: None,
            buf: Vec::new(),
        })
    }

    fn open_aiff(mut file: File, file_len: u64) -> YamAarResult<RawPcmReader> {
        const F: &str = "AIFF";
        let head = read_at(&mut file, 0, 12, F)?;
        if head.len() < 12
            || &head[0..4] != b"FORM"
            || (&head[8..12] != b"AIFF" && &head[8..12] != b"AIFC")
        {
            return Err(bad(F, "not a FORM/AIFF file"));
        }
        let aifc = &head[8..12] == b"AIFC";
        let mut comp = *b"NONE";
        let (mut ch, mut frames, mut bits, mut rate) = (0usize, 0usize, 0u16, 0.0f64);
        let mut have_comm = false;
        let mut sound: Option<(u64, u64)> = None;
        let mut pos = 12u64;
        while pos + 8 <= file_len {
            let h = read_at(&mut file, pos, 8, F)?;
            if h.len() < 8 {
                break;
            }
            let id = [h[0], h[1], h[2], h[3]];
            let size = u32::from_be_bytes([h[4], h[5], h[6], h[7]]) as u64;
            let body = pos + 8;
            let end = body + size;
            let avail = end.min(file_len);
            if &id == b"COMM" {
                if avail - body < 18 {
                    return Err(bad(F, "COMM chunk too short"));
                }
                let c = read_at(&mut file, body, ((avail - body) as usize).min(22), F)?;
                if c.len() < 18 {
                    return Err(bad(F, "truncated COMM chunk"));
                }
                ch = u16::from_be_bytes([c[0], c[1]]) as usize;
                frames = u32::from_be_bytes([c[2], c[3], c[4], c[5]]) as usize;
                bits = u16::from_be_bytes([c[6], c[7]]);
                rate = crate::aiff::decode_extended(&c[8..18]);
                if aifc && c.len() >= 22 {
                    comp = c[18..22].try_into().unwrap_or(*b"NONE");
                }
                have_comm = true;
            } else if &id == b"SSND" && avail - body >= 8 {
                let o = read_at(&mut file, body, 4, F)?;
                if o.len() == 4 {
                    let offset = u32::from_be_bytes([o[0], o[1], o[2], o[3]]) as u64;
                    if body + 8 + offset <= avail {
                        sound = Some((body + 8 + offset, avail - (body + 8 + offset)));
                    }
                }
            }
            if end > file_len {
                break;
            }
            pos = end + (size & 1);
        }
        if !have_comm {
            return Err(bad(F, "no COMM chunk"));
        }
        let (start, len) = sound.ok_or_else(|| bad(F, "no SSND chunk"))?;
        if !(1.0..4_294_967_295.0).contains(&rate) {
            return Err(bad(F, "unsupported channel count or sample rate"));
        }
        let (kind, big) = match (&comp, bits) {
            (b"NONE" | b"twos" | b"in24" | b"in32", 8) => (Kind::I8, true),
            (b"NONE" | b"twos" | b"in24" | b"in32", 16) => (Kind::I16, true),
            (b"NONE" | b"twos" | b"in24" | b"in32", 24) => (Kind::I24, true),
            (b"NONE" | b"twos" | b"in24" | b"in32", 32) => (Kind::I32, true),
            (b"sowt", 16) => (Kind::I16, false),
            (b"sowt", 24) => (Kind::I24, false),
            (b"sowt", 32) => (Kind::I32, false),
            (b"raw ", 8) => (Kind::U8, true),
            (b"fl32" | b"FL32", 32) => (Kind::F32, true),
            (b"fl64" | b"FL64", 64) => (Kind::F64, true),
            _ => {
                return Err(YamAarError::Unsupported(format!(
                    "AIFF {bits}-bit samples, compression '{}' cannot be streamed",
                    String::from_utf8_lossy(&comp)
                )))
            }
        };
        Self::finish(
            file,
            F,
            start,
            len,
            Some(frames),
            ch,
            rate.round() as u32,
            kind,
            big,
        )
    }

    fn open_au(mut file: File, file_len: u64) -> YamAarResult<RawPcmReader> {
        const F: &str = "AU";
        let h = read_at(&mut file, 0, 24, F)?;
        if h.len() < 24 || &h[..4] != b".snd" {
            return Err(bad(F, "not an .au file"));
        }
        let be = |o: usize| u32::from_be_bytes([h[o], h[o + 1], h[o + 2], h[o + 3]]);
        let offset = be(4) as u64;
        let size = be(8);
        let enc = be(12);
        let rate = be(16);
        let ch = be(20) as usize;
        if offset < 24 || offset > file_len {
            return Err(bad(F, "bad data offset"));
        }
        let end = if size == u32::MAX {
            file_len
        } else {
            (offset + size as u64).min(file_len)
        };
        let kind = match enc {
            2 => Kind::I8,
            3 => Kind::I16,
            4 => Kind::I24,
            5 => Kind::I32,
            6 => Kind::F32,
            7 => Kind::F64,
            other => {
                return Err(YamAarError::Unsupported(format!(
                    "AU encoding {other} cannot be streamed"
                )))
            }
        };
        if ch > 64 {
            return Err(bad(F, "bad channel count or sample rate"));
        }
        Self::finish(file, F, offset, end - offset, None, ch, rate, kind, true)
    }

    fn open_caf(mut file: File, file_len: u64) -> YamAarResult<RawPcmReader> {
        const F: &str = "CAF";
        let head = read_at(&mut file, 0, 8, F)?;
        if head.len() < 8 || &head[..4] != b"caff" {
            return Err(bad(F, "not a CAF file"));
        }
        let mut desc: Option<(f64, [u8; 4], u32, usize, u32)> = None;
        let mut data: Option<(u64, u64)> = None;
        let mut p = 8u64;
        while p + 12 <= file_len {
            let h = read_at(&mut file, p, 12, F)?;
            if h.len() < 12 {
                break;
            }
            let id = [h[0], h[1], h[2], h[3]];
            let size = i64::from_be_bytes([h[4], h[5], h[6], h[7], h[8], h[9], h[10], h[11]]);
            let start = p + 12;
            let end = if size < 0 {
                file_len
            } else {
                (start + size as u64).min(file_len)
            };
            let len = end - start;
            if &id == b"desc" && len >= 32 {
                let b = read_at(&mut file, start, 32, F)?;
                if b.len() == 32 {
                    let rate = f64::from_be_bytes(b[..8].try_into().unwrap_or([0; 8]));
                    let fmt: [u8; 4] = b[8..12].try_into().unwrap_or([0; 4]);
                    let flags = u32::from_be_bytes(b[12..16].try_into().unwrap_or([0; 4]));
                    let ch = u32::from_be_bytes(b[24..28].try_into().unwrap_or([0; 4])) as usize;
                    let bits = u32::from_be_bytes(b[28..32].try_into().unwrap_or([0; 4]));
                    desc = Some((rate, fmt, flags, ch, bits));
                }
            } else if &id == b"data" && len >= 4 {
                data = Some((start + 4, len - 4)); // the first 4 bytes are the edit count
            }
            if size < 0 {
                break;
            }
            p = start + size as u64;
        }
        let (rate, fmt, flags, ch, bits) = desc.ok_or_else(|| bad(F, "no desc chunk"))?;
        let (start, len) = data.ok_or_else(|| bad(F, "no data chunk"))?;
        if !(1.0..4.0e6).contains(&rate) || ch > 64 {
            return Err(bad(F, "bad channel count or sample rate"));
        }
        if &fmt != b"lpcm" {
            return Err(YamAarError::Unsupported(format!(
                "CAF codec '{}' cannot be streamed (only linear PCM)",
                String::from_utf8_lossy(&fmt)
            )));
        }
        let (little, float, signed) = (flags & 2 != 0, flags & 1 != 0, flags & 4 != 0);
        let kind = match (float, bits / 8, signed) {
            (true, 4, _) => Kind::F32,
            (true, 8, _) => Kind::F64,
            (false, 1, true) => Kind::I8,
            (false, 1, false) => Kind::U8,
            (false, 2, _) => Kind::I16,
            (false, 3, _) => Kind::I24,
            (false, 4, _) => Kind::I32,
            _ => {
                return Err(bad(F, &format!("{bits}-bit linear PCM is not decoded")));
            }
        };
        Self::finish(file, F, start, len, None, ch, rate as u32, kind, !little)
    }

    fn read_stereo(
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
        let bps = self.kind.bytes();
        let bpf = bps * self.channels;
        if self.buf.len() < n * bpf {
            self.buf.resize(n * bpf, 0);
        }
        if self.cursor != Some(start as u64) {
            self.file
                .seek(SeekFrom::Start(self.data_start + start as u64 * bpf as u64))
                .map_err(|e| bad("PCM", &format!("seek failed: {e}")))?;
        }
        let mut got = 0usize;
        while got < n * bpf {
            match self.file.read(&mut self.buf[got..n * bpf]) {
                Ok(0) => break,
                Ok(k) => got += k,
                Err(e) if e.kind() == std::io::ErrorKind::Interrupted => {}
                Err(e) => {
                    self.cursor = None;
                    return Err(bad("PCM", &format!("read failed: {e}")));
                }
            }
        }
        let frames = got / bpf;
        self.cursor = Some((start + frames) as u64);
        let right_ch = self.channels.min(2) - 1;
        for f in 0..frames {
            let o = f * bpf;
            out_l[f] = self.sample(o);
            out_r[f] = self.sample(o + right_ch * bps);
        }
        Ok(frames)
    }

    fn sample(&self, o: usize) -> f32 {
        let n = self.kind.bytes();
        let mut v = [0u8; 8]; // the sample's bytes in little-endian order
        let b = &self.buf[o..o + n];
        if self.big_endian {
            for (i, x) in b.iter().rev().enumerate() {
                v[i] = *x;
            }
        } else {
            v[..n].copy_from_slice(b);
        }
        match self.kind {
            Kind::I8 => f32::from(v[0] as i8) / 128.0,
            Kind::U8 => (f32::from(v[0]) - 128.0) / 128.0,
            Kind::I16 => f32::from(i16::from_le_bytes([v[0], v[1]])) / 32768.0,
            Kind::I24 => (i32::from_le_bytes([0, v[0], v[1], v[2]]) >> 8) as f32 / 8_388_608.0,
            Kind::I32 => {
                i32::from_le_bytes([v[0], v[1], v[2], v[3]]) as f64 as f32 / 2_147_483_648.0
            }
            Kind::F32 => f32::from_le_bytes([v[0], v[1], v[2], v[3]]),
            Kind::F64 => f64::from_le_bytes(v) as f32,
        }
    }
}

/// An open streamable audio file of any supported PCM container.
pub enum PcmFileReader {
    Wav(Box<WavFileReader>),
    Raw(Box<RawPcmReader>),
}

impl PcmFileReader {
    /// Detects the container from the magic bytes and parses its header (never the samples).
    pub fn open(path: &Path) -> YamAarResult<PcmFileReader> {
        let mut file = File::open(path)
            .map_err(|e| YamAarError::Invalid(format!("{}: {e}", path.display())))?;
        let len = file
            .metadata()
            .map_err(|e| YamAarError::Invalid(format!("cannot stat file: {e}")))?
            .len();
        let mut magic = [0u8; 4];
        file.read_exact(&mut magic)
            .map_err(|_| YamAarError::Invalid("file too short".into()))?;
        match &magic {
            b"RIFF" => Ok(PcmFileReader::Wav(Box::new(WavFileReader::open(path)?))),
            b"FORM" => Ok(PcmFileReader::Raw(Box::new(RawPcmReader::open_aiff(
                file, len,
            )?))),
            b".snd" => Ok(PcmFileReader::Raw(Box::new(RawPcmReader::open_au(
                file, len,
            )?))),
            b"caff" => Ok(PcmFileReader::Raw(Box::new(RawPcmReader::open_caf(
                file, len,
            )?))),
            _ => Err(YamAarError::Unsupported(
                "only WAV, AIFF, AU and CAF files can be streamed".into(),
            )),
        }
    }

    pub fn frames(&self) -> usize {
        match self {
            PcmFileReader::Wav(r) => r.frames(),
            PcmFileReader::Raw(r) => r.frames,
        }
    }
    pub fn sample_rate(&self) -> u32 {
        match self {
            PcmFileReader::Wav(r) => r.sample_rate(),
            PcmFileReader::Raw(r) => r.rate,
        }
    }
    pub fn channels(&self) -> usize {
        match self {
            PcmFileReader::Wav(r) => r.channels(),
            PcmFileReader::Raw(r) => r.channels,
        }
    }

    /// See [`WavFileReader::read_stereo`]: same contract for every container.
    pub fn read_stereo(
        &mut self,
        start: usize,
        out_l: &mut [f32],
        out_r: &mut [f32],
    ) -> YamAarResult<usize> {
        match self {
            PcmFileReader::Wav(r) => r.read_stereo(start, out_l, out_r),
            PcmFileReader::Raw(r) => r.read_stereo(start, out_l, out_r),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{aiff, au, caf, wav, AudioBuffer, SampleFormat};
    use std::sync::atomic::{AtomicU32, Ordering};

    fn tmp(name: &str) -> std::path::PathBuf {
        static N: AtomicU32 = AtomicU32::new(0);
        let d = std::env::temp_dir().join(format!(
            "yamaar-pcmfile-{}-{}",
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

    /// Reads the whole file through `PcmFileReader` in odd-sized blocks and compares with the in-memory decode.
    fn assert_same(path: &std::path::Path, reference: &AudioBuffer, what: &str) {
        let mut r = PcmFileReader::open(path).unwrap_or_else(|e| panic!("{what}: {e}"));
        let n = reference.channels[0].len();
        assert_eq!(
            (r.frames(), r.sample_rate(), r.channels()),
            (n, reference.sample_rate, reference.channels.len()),
            "{what}"
        );
        let right = reference.channels.len().min(2) - 1;
        let (mut gl, mut gr) = (vec![0.0f32; n], vec![0.0f32; n]);
        let mut at = 0;
        for size in [1usize, 333, 1024, 77, 4096].iter().cycle() {
            if at >= n {
                break;
            }
            let end = (at + size).min(n);
            let got = r
                .read_stereo(at, &mut gl[at..end], &mut gr[at..end])
                .unwrap();
            assert_eq!(got, end - at, "{what}");
            at = end;
        }
        assert_eq!(gl, reference.channels[0], "{what}: left");
        assert_eq!(gr, reference.channels[right], "{what}: right");
        // a backward seek reads the same
        let mut l = vec![0.0f32; 50];
        let mut rr = vec![0.0f32; 50];
        assert_eq!(r.read_stereo(100, &mut l, &mut rr).unwrap(), 50);
        assert_eq!(l, reference.channels[0][100..150], "{what}: re-read");
        // past the end
        assert_eq!(r.read_stereo(n, &mut l, &mut rr).unwrap(), 0);
    }

    #[test]
    fn aiff_au_and_caf_match_their_in_memory_decoders_bit_for_bit() {
        for fmt in [
            SampleFormat::Pcm16,
            SampleFormat::Pcm24,
            SampleFormat::Pcm32,
            SampleFormat::Float32,
        ] {
            for ch in [1usize, 2, 3] {
                let src = pattern(ch, 6000);
                let tag = format!("{fmt:?} {ch}ch");
                if fmt != SampleFormat::Float32 {
                    let p = tmp("a.aiff");
                    std::fs::write(&p, aiff::write(&src, fmt, None).unwrap()).unwrap();
                    assert_same(
                        &p,
                        &aiff::read(&std::fs::read(&p).unwrap()).unwrap(),
                        &format!("aiff {tag}"),
                    );
                }
                let p = tmp("a.au");
                std::fs::write(&p, au::write(&src, fmt, None).unwrap()).unwrap();
                assert_same(
                    &p,
                    &au::read(&std::fs::read(&p).unwrap()).unwrap(),
                    &format!("au {tag}"),
                );
                let p = tmp("a.caf");
                std::fs::write(&p, caf::write(&src, fmt, None).unwrap()).unwrap();
                assert_same(
                    &p,
                    &caf::read(&std::fs::read(&p).unwrap()).unwrap(),
                    &format!("caf {tag}"),
                );
                let p = tmp("a.wav");
                std::fs::write(&p, wav::write(&src, fmt, None).unwrap()).unwrap();
                assert_same(
                    &p,
                    &wav::read(&std::fs::read(&p).unwrap()).unwrap(),
                    &format!("wav {tag}"),
                );
            }
        }
    }

    #[test]
    fn truncated_files_stream_as_far_as_the_in_memory_decoder_reads() {
        let src = pattern(2, 4000);
        for (name, mut bytes) in [
            (
                "t.aiff",
                aiff::write(&src, SampleFormat::Pcm24, None).unwrap(),
            ),
            ("t.au", au::write(&src, SampleFormat::Pcm16, None).unwrap()),
            (
                "t.caf",
                caf::write(&src, SampleFormat::Pcm24, None).unwrap(),
            ),
        ] {
            bytes.truncate(bytes.len() - 5000);
            let p = tmp(name);
            std::fs::write(&p, &bytes).unwrap();
            let reference = match name {
                "t.aiff" => aiff::read(&bytes),
                "t.au" => au::read(&bytes),
                _ => caf::read(&bytes),
            }
            .unwrap();
            assert!(reference.channels[0].len() < 4000);
            assert_same(&p, &reference, name);
        }
    }

    #[test]
    fn compressed_and_foreign_files_are_refused_not_misread() {
        // mu-law AU
        let mut b = au::write(&pattern(1, 100), SampleFormat::Pcm16, None).unwrap();
        b[15] = 1; // encoding 1 = mu-law
        let p = tmp("u.au");
        std::fs::write(&p, &b).unwrap();
        assert!(matches!(
            PcmFileReader::open(&p),
            Err(YamAarError::Unsupported(_))
        ));
        // random bytes and a missing file
        let p = tmp("junk.bin");
        std::fs::write(&p, b"this is not audio at all").unwrap();
        assert!(PcmFileReader::open(&p).is_err());
        assert!(PcmFileReader::open(&tmp("nothing.aiff")).is_err());
        // a header with no data
        let p = tmp("h.aiff");
        std::fs::write(
            &p,
            &aiff::write(&pattern(2, 10), SampleFormat::Pcm16, None).unwrap()[..30],
        )
        .unwrap();
        assert!(PcmFileReader::open(&p).is_err());
    }
}
