//! AAC decoder against files from ffmpeg's native AAC encoder (all sampling rates it supports, mono / stereo, M/S,
//! intensity stereo, PNS, TNS, short blocks) and ffmpeg's own decode of the ADTS files (`*.aacpcm`, f32le).
use yamaar_media::aac;

fn dir() -> std::path::PathBuf {
    std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/codec")
}

#[test]
fn adts_matches_ffmpeg_decodes() {
    let mut n = 0;
    for e in std::fs::read_dir(dir()).unwrap() {
        let p = e.unwrap().path();
        if p.extension().and_then(|x| x.to_str()) != Some("aac") {
            continue;
        }
        let want = std::fs::read(p.with_extension("aacpcm")).unwrap();
        let got = aac::read(&std::fs::read(&p).unwrap()).unwrap();
        let ch = got.channels.len();
        let name = p.file_name().unwrap().to_str().unwrap().to_string();
        let wf = want.len() / 4 / ch;
        let mut worst = 0.0f64;
        let mut peak = 0.0f64;
        for f in 0..got.frames().min(wf) {
            for c in 0..ch {
                let o = (f * ch + c) * 4;
                let w = f32::from_le_bytes(want[o..o + 4].try_into().unwrap()) as f64;
                worst = worst.max((got.channels[c][f] as f64 - w).abs());
                peak = peak.max(w.abs());
            }
        }
        assert_eq!(got.frames(), wf, "{name}: frames");
        assert!(worst < 1e-5, "{name}: {worst}");
        assert!(peak > 0.3, "{name}: silent reference");
        n += 1;
    }
    assert!(n >= 16, "{n} files"); // 12 LC + 4 Main-profile (prediction)
}

fn read_ref(name: &str) -> (Vec<f32>, usize) {
    let want = std::fs::read(dir().join(format!("{name}.aacpcm"))).unwrap();
    let ch = aac::read(&std::fs::read(dir().join(format!("{name}.aac"))).unwrap())
        .unwrap()
        .channels
        .len();
    (
        want.as_chunks()
            .0
            .iter()
            .map(|b| f32::from_le_bytes(*b))
            .collect(),
        ch,
    )
}

#[test]
fn m4a_files_decode_like_adts_after_the_edit_list_skip() {
    let mut n = 0;
    for e in std::fs::read_dir(dir()).unwrap() {
        let p = e.unwrap().path();
        if p.extension().and_then(|x| x.to_str()) != Some("m4a") {
            continue;
        }
        if !p.with_extension("aacpcm").exists() {
            continue; // ALAC files have their own test (alac_read.rs)
        }
        let name = p.file_stem().unwrap().to_str().unwrap().to_string();
        let got = aac::read(&std::fs::read(&p).unwrap()).unwrap();
        let (want, ch) = read_ref(&name);
        assert_eq!(got.channels.len(), ch, "{name}");
        // ffmpeg's decode of the .m4a is the ADTS decode without the first 1024 samples (priming, from `elst`)
        assert_eq!(got.frames(), want.len() / ch - 1024, "{name}: frames");
        let mut worst = 0.0f64;
        for f in 0..got.frames() {
            for c in 0..ch {
                let w = want[(f + 1024) * ch + c] as f64;
                worst = worst.max((got.channels[c][f] as f64 - w).abs());
            }
        }
        assert!(worst < 1e-5, "{name}: {worst}");
        n += 1;
    }
    assert!(n >= 12, "{n} files");
}

#[test]
fn rates_and_channels_come_from_the_stream() {
    let a = aac::read(&std::fs::read(dir().join("a44s.aac")).unwrap()).unwrap();
    assert_eq!((a.sample_rate, a.channels.len()), (44100, 2));
    let m = aac::read(&std::fs::read(dir().join("c22m.m4a")).unwrap()).unwrap();
    assert_eq!((m.sample_rate, m.channels.len()), (22050, 1));
    let g = aac::read(&std::fs::read(dir().join("g96s.aac")).unwrap()).unwrap();
    assert_eq!(g.sample_rate, 96000);
    let f = aac::read(&std::fs::read(dir().join("f8m.aac")).unwrap()).unwrap();
    assert_eq!(f.sample_rate, 8000);
}

#[test]
fn id3_prefix_truncation_and_damage_never_panic() {
    let raw = std::fs::read(dir().join("a44s.aac")).unwrap();
    let plain = aac::read(&raw).unwrap();
    let mut tagged = b"ID3\x04\x00\x00\x00\x00\x00\x0a".to_vec();
    tagged.extend([0u8; 10]);
    tagged.extend(&raw);
    assert_eq!(aac::read(&tagged).unwrap().channels, plain.channels);
    let cut = aac::read(&raw[..raw.len() / 2]).unwrap();
    assert!(cut.frames() > 0 && cut.frames() < plain.frames());
    let mut d = raw.clone();
    for i in (300..d.len()).step_by(29) {
        d[i] ^= 0x5A;
    }
    let _ = aac::read(&d);
    assert!(aac::read(&[]).is_err());
    assert!(aac::read(&[0u8; 4000]).is_err());
    // an MP4 that has no audio track
    let mut ftyp = vec![0, 0, 0, 16];
    ftyp.extend(b"ftypM4A \0\0\0\0");
    assert!(aac::read(&ftyp).is_err());
}

#[test]
fn a_frame_with_an_unsupported_tool_is_silence_not_a_crash() {
    // flip the bits right after the first frame's ADTS header: whatever it decodes to, the file keeps its length
    let raw = std::fs::read(dir().join("a44s.aac")).unwrap();
    let plain = aac::read(&raw).unwrap();
    let mut d = raw.clone();
    d[7] = 0xFF;
    d[8] = 0xFF;
    let got = aac::read(&d).unwrap();
    assert_eq!(got.frames(), plain.frames());
}
