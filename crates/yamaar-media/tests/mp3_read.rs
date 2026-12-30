//! MP3 decoder against files from ffmpeg's libmp3lame encoder (MPEG-1 44.1 / 48 / 32 kHz, MPEG-2 22.05 / 24 / 16 kHz,
//! MPEG-2.5 11.025 / 8 kHz; joint / plain stereo, mono, CBR and VBR; clicks force short blocks) and ffmpeg's own decode.
//! `m_is*.mp3` are lame files whose headers were edited to switch intensity stereo on (MPEG-1: right-channel scale factors also
//! randomised, a valid stream; `m_isl*`: MPEG-2 LSF, header edit only, so the right channel decodes to noise): no encoder here
//! writes intensity stereo, so ffmpeg's decode of the edited file is the reference.
use yamaar_media::mp3;

#[test]
fn matches_ffmpeg_decodes() {
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/codec");
    let mut n = 0;
    for e in std::fs::read_dir(&dir).unwrap() {
        let p = e.unwrap().path();
        if p.extension().and_then(|x| x.to_str()) != Some("mp3") {
            continue;
        }
        let want = std::fs::read(p.with_extension("pcmf")).unwrap();
        let got = mp3::read(&std::fs::read(&p).unwrap()).unwrap();
        let ch = got.channels.len();
        let name = p.file_name().unwrap().to_str().unwrap().to_string();
        let wf = want.len() / 4 / ch;
        assert_eq!(got.frames(), wf, "{name}: frames");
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
        eprintln!("{name}: worst {worst:e} peak {peak}");
        // relative to the peak when it exceeds 1: the doctored LSF intensity files decode to loud noise
        assert!(worst < 5e-6 * peak.max(1.0), "{name}: {worst}");
        assert!(peak > 0.3, "{name}: silent reference");
        n += 1;
    }
    assert!(n >= 16, "{n} files"); // 11 lame files + 3 MPEG-1 and 2 MPEG-2 intensity-stereo files
}

fn fixture(name: &str) -> Vec<u8> {
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/codec");
    std::fs::read(dir.join(name)).unwrap()
}

#[test]
fn channels_and_rates_come_from_the_stream() {
    let s = mp3::read(&fixture("m44s.mp3")).unwrap();
    assert_eq!((s.sample_rate, s.channels.len()), (44100, 2));
    let m = mp3::read(&fixture("m24m.mp3")).unwrap();
    assert_eq!((m.sample_rate, m.channels.len()), (24000, 1));
    let h = mp3::read(&fixture("m8.mp3")).unwrap();
    assert_eq!(h.sample_rate, 8000);
}

#[test]
fn id3v2_tag_in_front_is_skipped() {
    let plain = mp3::read(&fixture("m44m.mp3")).unwrap();
    let mut tagged = b"ID3\x04\x00\x00\x00\x00\x01\x05".to_vec(); // size 0x85 = 133 (syncsafe 1,5)
    tagged.extend(std::iter::repeat_n(0x41u8, 133));
    tagged.extend(fixture("m44m.mp3"));
    let got = mp3::read(&tagged).unwrap();
    assert_eq!(got.channels, plain.channels);
}

#[test]
fn without_the_xing_frame_the_stream_is_not_trimmed() {
    let f = fixture("m44m.mp3");
    // locate the second frame: the first header after the tag frame
    let mut at = 4;
    while !(f[at] == 0xFF && f[at + 1] & 0xE0 == 0xE0 && at > 200) {
        at += 1;
    }
    let got = mp3::read(&f[at..]).unwrap();
    let with_tag = mp3::read(&f).unwrap();
    assert!(
        got.frames() > with_tag.frames(),
        "no gapless trim without the tag"
    );
    assert_eq!(got.frames() % 1152, 0);
}

#[test]
fn damaged_and_empty_input_is_an_error_or_short_never_a_panic() {
    assert!(mp3::read(&[]).is_err());
    assert!(mp3::read(&[0u8; 5000]).is_err());
    let f = fixture("m44s.mp3");
    // cut in the middle of a frame
    let cut = mp3::read(&f[..f.len() / 2]).unwrap();
    assert!(cut.frames() > 0 && cut.frames() < 22050);
    // flip bytes in the audio data
    let mut d = f.clone();
    for i in (600..d.len()).step_by(37) {
        d[i] ^= 0x5A;
    }
    let _ = mp3::read(&d);
}
