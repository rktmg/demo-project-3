//! Waveform peaks: for each of `n` equal slices of the audio, the lowest and highest sample over all channels.
//! The numbers come straight from the decoded samples; nothing is smoothed or invented. The preview card is a few hundred
//! pixels wide, so one level of `PEAKS` slices is enough for any file length (the work is a single pass over the samples).

use crate::AudioBuffer;

/// Number of slices the preview keeps (more than the card has pixels, so it stays sharp on high-DPI screens).
pub const PEAKS: usize = 2048;

/// `(min, max)` per slice, at most `n` slices (fewer when the file has fewer frames). Empty audio gives no slices.
pub fn peaks(buf: &AudioBuffer, n: usize) -> Vec<(f32, f32)> {
    let frames = buf.frames();
    if frames == 0 || n == 0 || buf.channels.is_empty() {
        return Vec::new();
    }
    let n = n.min(frames);
    (0..n)
        .map(|i| {
            let a = i * frames / n;
            let b = ((i + 1) * frames / n).max(a + 1);
            let (mut lo, mut hi) = (f32::MAX, f32::MIN);
            for ch in &buf.channels {
                for &x in &ch[a..b] {
                    if x.is_finite() {
                        lo = lo.min(x);
                        hi = hi.max(x);
                    }
                }
            }
            if lo > hi {
                (0.0, 0.0) // only invalid samples in this slice
            } else {
                (lo, hi)
            }
        })
        .collect()
}

/// What [`peaks_of_file`] measured.
pub struct FilePeaks {
    pub peaks: Vec<(f32, f32)>,
    pub sample_rate: u32,
    pub frames: usize,
    pub channels: usize,
}

/// [`peaks`] of a linear-PCM file (WAV, AIFF, AU, CAF) read block by block: only one block is in memory, however long the
/// file is. The result is identical to `peaks(&decoded_file, n)` for mono and stereo files. Files with more than two channels,
/// compressed files and unreadable files give `Err` (the caller decodes them in full, as before).
pub fn peaks_of_file(path: &std::path::Path, n: usize) -> Result<FilePeaks, String> {
    const BLOCK: usize = 65_536;
    let mut r = crate::pcm_file::PcmFileReader::open(path).map_err(|e| e.to_string())?;
    let (frames, rate, channels) = (r.frames(), r.sample_rate(), r.channels());
    if channels > 2 {
        return Err("more than two channels".into());
    }
    if frames == 0 || n == 0 {
        return Ok(FilePeaks {
            peaks: Vec::new(),
            sample_rate: rate,
            frames,
            channels,
        });
    }
    let n = n.min(frames);
    let mut acc = vec![(f32::MAX, f32::MIN); n];
    let (mut l, mut rr) = (vec![0.0f32; BLOCK], vec![0.0f32; BLOCK]);
    let mut at = 0usize;
    // slice i covers frames [i*frames/n, ((i+1)*frames/n).max(start+1)): a slice index for each frame
    let mut slice = 0usize;
    while at < frames {
        let want = BLOCK.min(frames - at);
        let got = r
            .read_stereo(at, &mut l[..want], &mut rr[..want])
            .map_err(|e| e.to_string())?;
        if got == 0 {
            return Err("the file is shorter than its header says".into());
        }
        for k in 0..got {
            let f = at + k;
            while slice + 1 < n && f >= ((slice + 1) * frames / n).max(slice * frames / n + 1) {
                slice += 1;
            }
            let (lo, hi) = &mut acc[slice];
            for x in if channels == 2 {
                [l[k], rr[k]]
            } else {
                [l[k], l[k]]
            } {
                if x.is_finite() {
                    *lo = lo.min(x);
                    *hi = hi.max(x);
                }
            }
        }
        at += got;
    }
    let peaks = acc
        .into_iter()
        .map(|(lo, hi)| if lo > hi { (0.0, 0.0) } else { (lo, hi) })
        .collect();
    Ok(FilePeaks {
        peaks,
        sample_rate: rate,
        frames,
        channels,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn peaks_are_the_real_extremes_of_each_slice() {
        let mut b = AudioBuffer::new(8000, 2, 1000);
        for i in 0..1000 {
            b.channels[0][i] = if i == 250 { 0.9 } else { 0.1 };
            b.channels[1][i] = if i == 760 { -0.8 } else { -0.05 };
        }
        let p = peaks(&b, 4);
        assert_eq!(p.len(), 4);
        assert_eq!(p[1].1, 0.9); // the spike sits in slice 1 (frames 250..500)
        assert_eq!(p[3].0, -0.8); // the dip sits in slice 3 (750..1000)
        assert_eq!(p[0], (-0.05, 0.1));
        assert!(p.iter().all(|&(lo, hi)| lo <= hi));
    }

    #[test]
    fn short_empty_and_invalid_audio_are_handled() {
        assert!(peaks(&AudioBuffer::new(8000, 1, 0), 100).is_empty());
        assert!(peaks(&AudioBuffer::new(8000, 1, 10), 0).is_empty());
        assert_eq!(
            peaks(&AudioBuffer::new(8000, 1, 10), 100).len(),
            10,
            "no more slices than frames"
        );
        let mut b = AudioBuffer::new(8000, 1, 4);
        b.channels[0] = vec![f32::NAN, f32::INFINITY, 0.5, -0.5];
        let p = peaks(&b, 2);
        assert_eq!(p, vec![(0.0, 0.0), (-0.5, 0.5)]);
    }

    #[test]
    fn a_long_file_is_one_pass_and_keeps_its_loudest_sample() {
        let mut b = AudioBuffer::new(48000, 1, 48000 * 600); // ten minutes
        b.channels[0][20_000_000] = 1.0;
        let p = peaks(&b, PEAKS);
        assert_eq!(p.len(), PEAKS);
        assert_eq!(p.iter().map(|x| x.1).fold(0.0f32, f32::max), 1.0);
    }

    #[test]
    fn file_peaks_equal_the_in_memory_peaks_for_every_slice_count() {
        use crate::{wav, SampleFormat};
        let dir = std::env::temp_dir().join(format!("yamaar-peaks-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        for ch in [1usize, 2] {
            for frames in [1usize, 7, 999, 70_001, 200_003] {
                let mut b = AudioBuffer::new(44100, ch, frames);
                for c in 0..ch {
                    for i in 0..frames {
                        b.channels[c][i] = (((i * 37 + c * 11) % 997) as f32 - 498.0) / 600.0;
                    }
                }
                let path = dir.join(format!("p{ch}-{frames}.wav"));
                std::fs::write(&path, wav::write(&b, SampleFormat::Float32, None).unwrap())
                    .unwrap();
                for n in [1usize, 3, 100, 2048, 5000] {
                    let got = peaks_of_file(&path, n).unwrap();
                    assert_eq!(got.peaks, peaks(&b, n), "{ch}ch {frames} frames {n} slices");
                    assert_eq!(
                        (got.frames, got.channels, got.sample_rate),
                        (frames, ch, 44100)
                    );
                }
            }
        }
        let mut three = AudioBuffer::new(8000, 3, 100);
        three.channels[2][5] = 0.9;
        let p = dir.join("three.wav");
        std::fs::write(&p, wav::write(&three, SampleFormat::Float32, None).unwrap()).unwrap();
        assert!(
            peaks_of_file(&p, 10).is_err(),
            "3 channels fall back to the full decoder"
        );
        assert!(peaks_of_file(&dir.join("missing.wav"), 10).is_err());
        let _ = std::fs::remove_dir_all(&dir);
    }
}
