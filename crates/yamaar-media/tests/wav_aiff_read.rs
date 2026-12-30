//! WAV and AIFF readers against files made by ffmpeg's muxers (8 / 16 / 24 / 32-bit integer, 32 / 64-bit float, mono / stereo /
//! 5.1, 11-96 kHz) and ffmpeg's own decode of them (`*.fpcm`, f32le).
use yamaar_media::{aiff, wav};

#[test]
fn every_wav_and_aiff_fixture_matches_ffmpeg() {
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/codec");
    let mut n = 0;
    for e in std::fs::read_dir(&dir).unwrap() {
        let p = e.unwrap().path();
        let ext = p.extension().and_then(|x| x.to_str()).unwrap_or("");
        let name = p.file_name().unwrap().to_str().unwrap().to_string();
        if !((ext == "wav" && name.starts_with("w_")) || (ext == "aif" && name.starts_with("i_"))) {
            continue;
        }
        let bytes = std::fs::read(&p).unwrap();
        let got = if ext == "wav" {
            wav::read(&bytes)
        } else {
            aiff::read(&bytes)
        }
        .unwrap_or_else(|e| panic!("{name}: {e}"));
        let want: Vec<f32> = std::fs::read(format!("{}.fpcm", p.display()))
            .unwrap()
            .as_chunks()
            .0
            .iter()
            .map(|c| f32::from_le_bytes(*c))
            .collect();
        let ch = got.channels.len();
        assert_eq!(got.frames(), want.len() / ch, "{name}: frames");
        let mut worst = 0f64;
        for f in 0..got.frames() {
            for c in 0..ch {
                worst =
                    worst.max((f64::from(got.channels[c][f]) - f64::from(want[f * ch + c])).abs());
            }
        }
        assert!(worst < 1e-7, "{name}: worst {worst:e}");
        n += 1;
    }
    assert!(n >= 11, "{n} files");
}
