//! The app's decode path reads FLAC, Ogg Vorbis, MP3 and AAC (ADTS / M4A) - the files are the codec fixtures.
use std::path::Path;

fn fx(name: &str) -> std::path::PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../yamaar-media/tests/fixtures/codec")
        .join(name)
}

#[test]
fn flac_ogg_and_mp3_files_decode_through_read_audio() {
    let f = yamaar_app::assets::read_audio(&fx("st44.flac")).unwrap();
    assert_eq!((f.sample_rate, f.channels.len()), (44100, 2));
    assert!(f.frames() > 4000);
    let o = yamaar_app::assets::read_audio(&fx("o44_q3.ogg")).unwrap();
    assert_eq!(
        (o.sample_rate, o.channels.len(), o.frames()),
        (44100, 2, 22050)
    );
    assert!(o.channels[0].iter().any(|v| v.abs() > 0.1));
    let m = yamaar_app::assets::read_audio(&fx("o44_q3.meta"));
    assert!(m.is_err());
    let m3 = yamaar_app::assets::read_audio(&fx("m44s.mp3")).unwrap();
    assert_eq!(
        (m3.sample_rate, m3.channels.len(), m3.frames()),
        (44100, 2, 22050)
    );
    let a = yamaar_app::assets::read_audio(&fx("a44s.aac")).unwrap();
    assert_eq!(
        (a.sample_rate, a.channels.len(), a.frames()),
        (44100, 2, 23552)
    );
    let a = yamaar_app::assets::read_audio(&fx("a44s.m4a")).unwrap();
    assert_eq!(
        (a.sample_rate, a.channels.len(), a.frames()),
        (44100, 2, 22528)
    );
    let a = yamaar_app::assets::read_audio(&fx("alac_s16.m4a")).unwrap();
    assert_eq!(
        (a.sample_rate, a.channels.len(), a.frames()),
        (44100, 2, 17640)
    );
    let a = yamaar_app::assets::read_audio(&fx("alac_8m.caf")).unwrap();
    assert_eq!(
        (a.sample_rate, a.channels.len(), a.frames()),
        (8000, 1, 3200)
    );
    let a = yamaar_app::assets::read_audio(&fx("au_s16.au")).unwrap();
    assert_eq!(
        (a.sample_rate, a.channels.len(), a.frames()),
        (16000, 2, 1600)
    );
    let a = yamaar_app::assets::read_audio(&fx("caf_f32le.caf")).unwrap();
    assert_eq!(
        (a.sample_rate, a.channels.len(), a.frames()),
        (16000, 2, 1600)
    );
    let tmp = std::env::temp_dir().join(format!("yam_dec_{}.mp3", std::process::id()));
    std::fs::write(&tmp, b"ID3").unwrap();
    let e = yamaar_app::assets::read_audio(&tmp).unwrap_err();
    assert!(e.contains("MP3"), "{e}");
    let _ = std::fs::remove_file(tmp);
    // formats still not decoded are refused by name
    let tmp = std::env::temp_dir().join(format!("yam_dec_{}.wma", std::process::id()));
    std::fs::write(&tmp, b"x").unwrap();
    let e = yamaar_app::assets::read_audio(&tmp).unwrap_err();
    assert!(e.contains("wma") && e.contains("AAC"), "{e}");
    let _ = std::fs::remove_file(tmp);
}
