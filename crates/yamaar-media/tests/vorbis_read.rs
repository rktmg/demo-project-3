//! Ogg Vorbis decoder against files from ffmpeg's libvorbis encoder (quality -1, 3, 8; mono and stereo; 22.05-48 kHz;
//! clicks force short blocks) and ffmpeg's own decode of them.
use yamaar_media::vorbis;

#[test]
fn matches_ffmpeg_decodes() {
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/codec");
    let mut n = 0;
    let mut worst_all = 0.0f64;
    for e in std::fs::read_dir(&dir).unwrap() {
        let p = e.unwrap().path();
        if p.extension().and_then(|x| x.to_str()) != Some("ogg") {
            continue;
        }
        let want = std::fs::read(p.with_extension("pcmf")).unwrap();
        let got = vorbis::read(&std::fs::read(&p).unwrap()).unwrap();
        let ch = got.channels.len();
        // the source lengths; the last page's granule position says so, ffmpeg's decode may keep encoder padding
        let name = p.file_name().unwrap().to_str().unwrap().to_string();
        let src = match &name[..3] {
            "o44" => 22050,
            "o48" => 20000,
            "o22" => 11025,
            _ => 12000,
        };
        assert_eq!(got.frames(), src, "{name}: frames");
        assert!(
            want.len() >= got.frames() * ch * 4,
            "{name}: ffmpeg decoded less"
        );
        let mut worst = 0.0f64;
        for f in 0..got.frames() {
            for c in 0..ch {
                let o = (f * ch + c) * 4;
                let w = f32::from_le_bytes(want[o..o + 4].try_into().unwrap()) as f64;
                worst = worst.max((got.channels[c][f] as f64 - w).abs());
            }
        }
        eprintln!("{:?}: worst {worst:e}", p.file_name().unwrap());
        assert!(worst < 2e-6, "{p:?}: {worst}");
        worst_all = worst_all.max(worst);
        n += 1;
    }
    assert_eq!(n, 12);
    eprintln!("ogg worst {worst_all:e}");
}

#[test]
fn damaged_input_is_refused_not_a_panic() {
    assert!(vorbis::read(&[]).is_err());
    assert!(vorbis::read(b"OggS\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0").is_err());
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/codec");
    let good = std::fs::read(dir.join("o44_q3.ogg")).unwrap();
    for cut in [10usize, 60, 300, 4000, good.len() - 5] {
        let _ = vorbis::read(&good[..cut]); // must not panic
    }
    let mut x = good.clone();
    for i in (200..x.len()).step_by(97) {
        x[i] ^= 0x5a;
    }
    let _ = vorbis::read(&x);
}
