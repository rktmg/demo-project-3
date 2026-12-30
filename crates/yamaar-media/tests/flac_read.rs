//! FLAC decoder against files made by ffmpeg's FLAC encoder (compression levels 0, 5 and 8: fixed and LPC predictors,
//! mid/side stereo, wasted bits) and ffmpeg's own decode of them.
use yamaar_media::{flac, SampleFormat};

fn dir() -> std::path::PathBuf {
    std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/codec")
}

#[test]
fn matches_ffmpeg_decodes_exactly() {
    let mut n = 0;
    for e in std::fs::read_dir(dir()).unwrap() {
        let p = e.unwrap().path();
        if p.extension().and_then(|x| x.to_str()) != Some("flac") {
            continue;
        }
        let want = std::fs::read(p.with_extension("pcm32")).unwrap();
        let got = flac::read(&std::fs::read(&p).unwrap()).unwrap();
        let ch = got.channels.len();
        assert_eq!(want.len(), got.frames() * ch * 4, "{p:?}");
        for f in 0..got.frames() {
            for c in 0..ch {
                let o = (f * ch + c) * 4;
                let w =
                    i32::from_le_bytes(want[o..o + 4].try_into().unwrap()) as f64 / 2147483648.0;
                let g = got.channels[c][f];
                assert!(
                    (g as f64 - w).abs() < 1.2e-7,
                    "{p:?} frame {f} ch {c}: {g} vs {w}"
                );
            }
        }
        n += 1;
    }
    assert_eq!(n, 12);
}

#[test]
fn reads_what_the_encoder_here_writes_and_refuses_damage() {
    let mut b = yamaar_media::AudioBuffer::new(44100, 2, 9000);
    for i in 0..9000 {
        b.channels[0][i] = ((i as f32) * 0.05).sin() * 0.6;
        b.channels[1][i] = ((i as f32) * 0.031).cos() * 0.4;
    }
    for fmt in [SampleFormat::Pcm16, SampleFormat::Pcm24] {
        let bytes = flac::write(&b, fmt, None).unwrap();
        let back = flac::read(&bytes).unwrap();
        assert_eq!((back.sample_rate, back.frames()), (44100, 9000));
        let tol = if fmt == SampleFormat::Pcm16 {
            2.0 / 32768.0
        } else {
            2.0 / 8388608.0
        };
        for c in 0..2 {
            for i in 0..9000 {
                assert!(
                    (back.channels[c][i] - b.channels[c][i]).abs() <= tol,
                    "{fmt:?} {c} {i}"
                );
            }
        }
        let mut bad = bytes.clone();
        let m = bad.len() / 2;
        bad[m] ^= 0x10;
        assert!(
            flac::read(&bad).is_err(),
            "a flipped bit must fail the frame CRC"
        );
    }
    assert!(flac::read(b"RIFF....").is_err());
    assert!(flac::read(&[]).is_err());
}
