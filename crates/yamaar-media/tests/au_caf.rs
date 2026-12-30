//! AU and CAF readers against ffmpeg's muxers and decoders (`*.fpcm`, f32le): linear PCM 16 / 24 / 32, float 32 / 64, both
//! byte orders (CAF), mu-law and A-law.
use yamaar_media::{au, caf};

fn dir() -> std::path::PathBuf {
    std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/codec")
}

#[test]
fn every_au_and_caf_file_matches_ffmpeg() {
    let mut n = 0;
    for e in std::fs::read_dir(dir()).unwrap() {
        let p = e.unwrap().path();
        let ext = p.extension().and_then(|x| x.to_str()).unwrap_or("");
        if (ext != "au" && ext != "caf")
            || p.file_name()
                .is_some_and(|n| n.to_string_lossy().starts_with("alac_"))
        {
            continue; // ALAC-in-CAF has its own test (alac_read.rs)
        }
        let bytes = std::fs::read(&p).unwrap();
        let got = if ext == "au" {
            au::read(&bytes)
        } else {
            caf::read(&bytes)
        }
        .unwrap();
        let want = std::fs::read(p.with_extension("fpcm")).unwrap();
        let name = p.file_name().unwrap().to_str().unwrap();
        assert_eq!(
            (got.sample_rate, got.channels.len(), got.frames()),
            (16000, 2, 1600),
            "{name}"
        );
        let mut worst = 0.0f64;
        for f in 0..got.frames() {
            for c in 0..2 {
                let o = (f * 2 + c) * 4;
                let w = f32::from_le_bytes(want[o..o + 4].try_into().unwrap()) as f64;
                worst = worst.max((got.channels[c][f] as f64 - w).abs());
            }
        }
        assert!(worst < 1e-6, "{name}: {worst}");
        n += 1;
    }
    assert_eq!(n, 15);
}

#[test]
fn bad_and_unsupported_files_are_errors() {
    assert!(au::read(b"nope").is_err());
    assert!(caf::read(b"nope").is_err());
    let mut a = std::fs::read(dir().join("au_s16.au")).unwrap();
    a[15] = 99; // unknown encoding
    assert!(au::read(&a)
        .unwrap_err()
        .to_string()
        .contains("not decoded"));
    // a CAF whose codec is not linear PCM
    let mut c = std::fs::read(dir().join("caf_s16le.caf")).unwrap();
    let at = c.windows(4).position(|w| w == b"lpcm").unwrap();
    c[at..at + 4].copy_from_slice(b"ima4");
    assert!(caf::read(&c).unwrap_err().to_string().contains("ima4"));
    // truncated files do not panic
    let full = std::fs::read(dir().join("caf_f32le.caf")).unwrap();
    let _ = caf::read(&full[..full.len() / 2]);
    let _ = au::read(&std::fs::read(dir().join("au_f32.au")).unwrap()[..30]);
}
