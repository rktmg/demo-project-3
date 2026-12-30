//! ALAC (M4A and CAF) against ffmpeg's decode of the same files (`tests/fixtures/codec/alac_*.{m4a,caf}` + `.fpcm`).
use yamaar_media::{alac, caf};

fn reference(path: &str, ch: usize) -> Vec<Vec<f32>> {
    let b = std::fs::read(path).unwrap();
    let f: Vec<f32> = b
        .as_chunks()
        .0
        .iter()
        .map(|c| f32::from_le_bytes(*c))
        .collect();
    (0..ch)
        .map(|c| f.iter().skip(c).step_by(ch).copied().collect())
        .collect()
}

fn check(name: &str, ext: &str, ch: usize) {
    let dir = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures/codec/");
    let bytes = std::fs::read(format!("{dir}{name}.{ext}")).unwrap();
    let got = if ext == "m4a" {
        alac::read_m4a(&bytes)
    } else {
        caf::read(&bytes)
    }
    .unwrap();
    let want = reference(&format!("{dir}{name}.{ext}.fpcm"), ch);
    assert_eq!(got.channels.len(), ch, "{name}.{ext} channels");
    assert_eq!(got.channels[0].len(), want[0].len(), "{name}.{ext} length");
    let mut worst = 0f32;
    for c in 0..ch {
        for (a, b) in got.channels[c].iter().zip(&want[c]) {
            worst = worst.max((a - b).abs());
        }
    }
    assert!(worst < 1e-6, "{name}.{ext}: max difference {worst}");
}

#[test]
fn alac_matches_ffmpeg() {
    for (n, ch) in [
        ("alac_s16", 2),
        ("alac_s24", 2),
        ("alac_m16", 1),
        ("alac_96", 2),
        ("alac_8m", 1),
    ] {
        check(n, "m4a", ch);
        check(n, "caf", ch);
    }
}

#[test]
fn alac_multichannel_matches_ffmpeg() {
    for ch in 3..=8 {
        check(&format!("alac_c{ch}"), "m4a", ch);
    }
}

/// 20 and 32-bit frames (uncompressed element mode, made by a script because no encoder here writes those depths; see
/// `docs/CODEC_STATUS.md`). `alac_u32_2` has no ffmpeg reference (ffmpeg refuses 32-bit stereo): its reference was parsed out of
/// the packets by an independent script. The 20 / 32-bit COMPRESSED path is therefore not verified.
#[test]
fn alac_20_and_32_bit_uncompressed_frames() {
    for (n, ch) in [
        ("alac_u16_2", 2),
        ("alac_u20_2", 2),
        ("alac_u20_1", 1),
        ("alac_u32_1", 1),
        ("alac_u32_2", 2),
    ] {
        check(n, "caf", ch);
    }
}

#[test]
fn alac_rejects_garbage() {
    assert!(alac::read_m4a(b"not an mp4 at all").is_err());
    let mut b = std::fs::read(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/tests/fixtures/codec/alac_s16.m4a"
    ))
    .unwrap();
    for x in b.iter_mut().skip(4000).step_by(7) {
        *x ^= 0x5a; // corrupt the packets: no panic, a result or an error
    }
    let _ = alac::read_m4a(&b);
}
