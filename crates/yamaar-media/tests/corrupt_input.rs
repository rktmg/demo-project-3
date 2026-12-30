//! Robustness regression (std only, deterministic): every decoder is given truncated and byte-flipped copies of real files.
//! A decoder may return an error or audio, but must never panic, hang or allocate without bound on damaged input.
use std::panic::{catch_unwind, AssertUnwindSafe};
use yamaar_media::{aac, aiff, alac, au, caf, flac_read, mp3, vorbis, wav};

type Reader = fn(&[u8]) -> yamaar_core::YamAarResult<yamaar_media::AudioBuffer>;

fn readers() -> Vec<(&'static str, Reader)> {
    vec![
        ("ogg", vorbis::read as Reader),
        ("flac", flac_read::read),
        ("mp3", mp3::read),
        ("aac", aac::read),
        ("m4a", alac::read_m4a),
        ("wav", wav::read),
        ("aif", aiff::read),
        ("au", au::read),
        ("caf", caf::read),
    ]
}

/// xorshift: the same damage on every run
fn next(s: &mut u64) -> u64 {
    *s ^= *s << 13;
    *s ^= *s >> 7;
    *s ^= *s << 17;
    *s
}

#[test]
fn damaged_files_never_panic() {
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/codec");
    let mut tried = 0usize;
    let mut failures = Vec::new();
    for (ext, read) in readers() {
        for e in std::fs::read_dir(&dir).unwrap() {
            let p = e.unwrap().path();
            if p.extension().and_then(|x| x.to_str()) != Some(ext) {
                continue;
            }
            let good = std::fs::read(&p).unwrap();
            if good.len() > 8 * 1024 {
                continue; // keeps the suite fast; the small files hold every header and frame type
            }
            let mut variants: Vec<(String, Vec<u8>)> = Vec::new();
            for cut in [
                0,
                1,
                4,
                11,
                27,
                44,
                good.len() / 3,
                good.len() / 2,
                good.len() - 1,
            ] {
                if cut < good.len() {
                    variants.push((format!("cut {cut}"), good[..cut].to_vec()));
                }
            }
            let mut seed = 0x9e37_79b9_7f4a_7c15u64 ^ good.len() as u64;
            for k in 0..8 {
                let mut b = good.clone();
                for _ in 0..1 + k % 4 {
                    let at = (next(&mut seed) as usize) % b.len();
                    b[at] ^= 1 << (next(&mut seed) % 8);
                }
                variants.push((format!("flip #{k}"), b));
            }
            for (what, bytes) in variants {
                tried += 1;
                let r = catch_unwind(AssertUnwindSafe(|| {
                    let _ = read(&bytes);
                }));
                if r.is_err() {
                    failures.push(format!(
                        "{} ({what})",
                        p.file_name().unwrap().to_string_lossy()
                    ));
                }
            }
        }
    }
    assert!(tried > 100, "only {tried} damaged files were tried");
    assert!(failures.is_empty(), "decoders panicked on: {failures:?}");
}
