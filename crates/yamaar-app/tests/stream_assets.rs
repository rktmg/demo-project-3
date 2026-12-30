//! E8 in the application: which files the live engine streams and which it decodes, through the app's own loaders.
use std::path::{Path, PathBuf};
use yamaar_app::assets::{audio_info, load_assets, load_assets_live, open_live, LiveAsset};
use yamaar_engine::{RenderSettings, Renderer, SourceProvider, STREAM_THRESHOLD_FRAMES};
use yamaar_media::{aiff, wav, AudioBuffer, SampleFormat};
use yamaar_model::{Asset, Clip, Project, Track, TrackKind};

fn dir(tag: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("yamaar-app-stream-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}

fn audio(frames: usize) -> AudioBuffer {
    let mut b = AudioBuffer::new(48000, 2, frames);
    for f in 0..frames {
        b.channels[0][f] = ((f % 2003) as f32 / 1001.5 - 1.0) * 0.2;
        b.channels[1][f] = ((f % 1009) as f32 / 504.5 - 1.0) * 0.2;
    }
    b
}

fn asset(id: &str, path: &Path) -> Asset {
    Asset {
        id: id.into(),
        storage: "absolute".into(),
        path: path.to_string_lossy().into_owned(),
        relative_path: String::new(),
        sample_rate: 48000.0,
        duration_seconds: 0.0,
        channels: 2,
        raw: yamaar_core::Obj::new(),
    }
}

#[test]
fn only_linear_pcm_files_above_the_threshold_are_streamed() {
    let d = dir("threshold");
    let long = audio(STREAM_THRESHOLD_FRAMES + 1);
    let at = audio(STREAM_THRESHOLD_FRAMES);
    for (name, b) in [("long.wav", &long), ("at.wav", &at)] {
        std::fs::write(
            d.join(name),
            wav::write(b, SampleFormat::Float32, None).unwrap(),
        )
        .unwrap();
    }
    assert!(
        matches!(open_live(&d.join("long.wav")), Ok(LiveAsset::Stream(a)) if a.frames() == STREAM_THRESHOLD_FRAMES + 1)
    );
    assert!(
        matches!(open_live(&d.join("at.wav")), Ok(LiveAsset::Memory(_))),
        "exactly at the threshold: short-file behaviour, decoded as before"
    );
    // AIFF is linear PCM too: it streams (FLAC / MP3 / OGG have no random-access reader here and are decoded in full)
    for (name, bytes) in [
        (
            "long.aiff",
            aiff::write(&long, SampleFormat::Pcm24, None).unwrap(),
        ),
        (
            "long.au",
            yamaar_media::au::write(&long, SampleFormat::Pcm16, None).unwrap(),
        ),
        (
            "long.caf",
            yamaar_media::caf::write(&long, SampleFormat::Float32, None).unwrap(),
        ),
    ] {
        std::fs::write(d.join(name), bytes).unwrap();
        assert!(
            matches!(open_live(&d.join(name)), Ok(LiveAsset::Stream(a)) if a.frames() == STREAM_THRESHOLD_FRAMES + 1),
            "{name} streams"
        );
    }
    // a SHORT compressed file is decoded into memory as before
    std::fs::write(
        d.join("short.flac"),
        yamaar_media::flac::write(&audio(4800), SampleFormat::Pcm16, None).unwrap(),
    )
    .unwrap();
    assert!(matches!(
        open_live(&d.join("short.flac")),
        Ok(LiveAsset::Memory(_))
    ));
    // mu-law AU cannot be streamed and falls back to the decoder
    let mut mu = yamaar_media::au::write(&audio(2000), SampleFormat::Pcm16, None).unwrap();
    mu[15] = 1;
    std::fs::write(d.join("mu.au"), mu).unwrap();
    assert!(matches!(
        open_live(&d.join("mu.au")),
        Ok(LiveAsset::Memory(_)) | Err(_)
    ));
    // errors are the decoder's own
    assert!(open_live(&d.join("missing.wav")).is_err());
    std::fs::write(d.join("bad.wav"), b"RIFFnotawavefileatall").unwrap();
    assert!(open_live(&d.join("bad.wav")).is_err());
    std::fs::write(d.join("x.xyz"), b"data").unwrap();
    assert!(open_live(&d.join("x.xyz")).is_err());
    let _ = std::fs::remove_dir_all(&d);
}

#[test]
fn live_loader_streams_long_assets_while_the_export_loader_still_decodes_everything() {
    let d = dir("loaders");
    let long = audio(STREAM_THRESHOLD_FRAMES + 5000);
    std::fs::write(
        d.join("long.wav"),
        wav::write(&long, SampleFormat::Float32, None).unwrap(),
    )
    .unwrap();
    std::fs::write(
        d.join("short.wav"),
        wav::write(&audio(4800), SampleFormat::Float32, None).unwrap(),
    )
    .unwrap();

    let mut p = Project::new("t", "T");
    p.settings.bpm = 120.0;
    p.tracks.push(Track::new(100, "Master", TrackKind::Master));
    for (i, (id, file, beats)) in [("long", "long.wav", 130.0), ("short", "short.wav", 0.2)]
        .iter()
        .enumerate()
    {
        p.assets.push(asset(id, &d.join(file)));
        p.tracks
            .push(Track::new(i as i64 + 1, "T", TrackKind::Audio));
        p.clips.push(Clip::new_audio(
            10 + i as i64,
            i as i64 + 1,
            id,
            0.0,
            *beats,
        ));
    }

    let (live, rep) = load_assets_live(&p, &d, None);
    assert!(rep.problems.is_empty(), "{:?}", rep.problems);
    assert_eq!(rep.loaded, 2);
    assert!(live.is_streamed("long") && !live.is_streamed("short"));

    let rs = RenderSettings {
        sample_rate: 48000,
        tail_seconds: 0.0,
        ..Default::default()
    };
    let r = Renderer::new_shared(&p, &live, &rs);
    assert_eq!(
        r.streamed_clips(),
        1,
        "the long clip streams, the short one is mixed from memory"
    );
    assert!(r.warnings.is_empty(), "{:?}", r.warnings);

    // export and freeze load through `load_assets`: everything decoded, byte for byte what the streaming path would play
    let (full, rep2) = load_assets(&p, &d, None);
    assert!(rep2.problems.is_empty());
    assert_eq!(full.audio("long").unwrap().channels, long.channels);
    assert_eq!(
        live.audio("long").unwrap().channels,
        long.channels,
        "offline access to a streamed asset decodes on demand"
    );

    // a missing file is reported (not silently skipped) and a project without the asset on disk still builds
    std::fs::remove_file(d.join("short.wav")).unwrap();
    let (_, rep3) = load_assets_live(&p, &d, None);
    assert_eq!(rep3.problems.len(), 1);
    assert!(rep3.problems[0].contains("short"), "{:?}", rep3.problems);
    let _ = std::fs::remove_dir_all(&d);
}

#[test]
fn importing_a_long_wav_reads_its_header_not_its_samples() {
    let d = dir("info");
    let b = audio(STREAM_THRESHOLD_FRAMES + 123);
    std::fs::write(
        d.join("a.wav"),
        wav::write(&b, SampleFormat::Pcm24, None).unwrap(),
    )
    .unwrap();
    std::fs::write(
        d.join("a.aiff"),
        aiff::write(&audio(5000), SampleFormat::Pcm16, None).unwrap(),
    )
    .unwrap();
    let i = audio_info(&d.join("a.wav")).unwrap();
    assert_eq!(
        (i.sample_rate, i.frames, i.channels),
        (48000, STREAM_THRESHOLD_FRAMES + 123, 2)
    );
    let j = audio_info(&d.join("a.aiff")).unwrap();
    assert_eq!((j.sample_rate, j.frames, j.channels), (48000, 5000, 2));
    assert!(audio_info(&d.join("missing.wav")).is_err());
    std::fs::write(d.join("bad.wav"), b"junk").unwrap();
    assert!(audio_info(&d.join("bad.wav")).is_err());
    let _ = std::fs::remove_dir_all(&d);
}

fn stream_samples(a: &yamaar_engine::StreamAsset) -> Vec<Vec<f32>> {
    let mut r = yamaar_media::pcm_file::PcmFileReader::open(a.path()).unwrap();
    let n = r.frames();
    let (mut l, mut rr) = (vec![0.0f32; n], vec![0.0f32; n]);
    let mut pos = 0;
    while pos < n {
        let m = (n - pos).min(65536);
        let got = r
            .read_stereo(pos, &mut l[pos..pos + m], &mut rr[pos..pos + m])
            .unwrap();
        assert_eq!(got, m);
        pos += m;
    }
    vec![l, rr]
}

#[test]
fn long_compressed_files_are_decoded_once_to_a_disk_cache_and_streamed_from_it() {
    let d = dir("compressed");
    let long = audio(STREAM_THRESHOLD_FRAMES + 3000);
    let flac = yamaar_media::flac::write(&long, SampleFormat::Pcm16, None).unwrap();
    std::fs::write(d.join("long.flac"), &flac).unwrap();
    let full = yamaar_app::assets::read_audio(&d.join("long.flac")).unwrap();
    // the first open decodes and caches; what streams equals the full decode bit for bit
    let LiveAsset::Stream(a) = open_live(&d.join("long.flac")).unwrap() else {
        panic!("a long FLAC streams");
    };
    assert_eq!(a.frames(), STREAM_THRESHOLD_FRAMES + 3000);
    let got = stream_samples(&a);
    assert_eq!(got[0], full.channels[0]);
    assert_eq!(got[1], full.channels[1]);
    // the info call reads the cache's header only
    let info = audio_info(&d.join("long.flac")).unwrap();
    assert_eq!(
        (info.frames, info.channels, info.sample_rate),
        (STREAM_THRESHOLD_FRAMES + 3000, 2, 48000)
    );
    // a second open reuses the same cache file (same path, untouched content)
    let first = a.path().to_path_buf();
    let before = std::fs::read(&first).unwrap();
    let LiveAsset::Stream(b) = open_live(&d.join("long.flac")).unwrap() else {
        panic!();
    };
    assert_eq!(b.path(), first.as_path());
    assert_eq!(std::fs::read(&first).unwrap(), before);
    // a changed source gets a new cache and the new audio
    let other = audio(STREAM_THRESHOLD_FRAMES + 7000);
    std::fs::write(
        d.join("long.flac"),
        yamaar_media::flac::write(&other, SampleFormat::Pcm16, None).unwrap(),
    )
    .unwrap();
    let LiveAsset::Stream(c) = open_live(&d.join("long.flac")).unwrap() else {
        panic!();
    };
    assert_eq!(c.frames(), STREAM_THRESHOLD_FRAMES + 7000);
    assert_ne!(c.path(), first.as_path());
    // Ogg Vorbis, MP3 and AAC made by ffmpeg (when it is installed): each streams and equals its own full decode
    if std::process::Command::new("ffmpeg")
        .arg("-version")
        .output()
        .is_ok()
    {
        std::fs::write(
            d.join("src.wav"),
            wav::write(&long, SampleFormat::Pcm16, None).unwrap(),
        )
        .unwrap();
        for name in ["long2.ogg", "long2.mp3", "long2.m4a"] {
            let ok = std::process::Command::new("ffmpeg")
                .args(["-y", "-v", "error", "-i"])
                .arg(d.join("src.wav"))
                .arg(d.join(name))
                .status()
                .is_ok_and(|s| s.success());
            if !ok {
                continue;
            }
            let Ok(full) = yamaar_app::assets::read_audio(&d.join(name)) else {
                continue;
            };
            if full.channels[0].len() <= STREAM_THRESHOLD_FRAMES {
                continue;
            }
            let LiveAsset::Stream(o) = open_live(&d.join(name)).unwrap() else {
                panic!("a long {name} streams");
            };
            assert_eq!(o.frames(), full.channels[0].len(), "{name}");
            let got = stream_samples(&o);
            assert_eq!(got[0], full.channels[0], "{name} left");
            assert_eq!(got[1], full.channels[1], "{name} right");
            eprintln!("{name}: streamed from the cache, bit-exact with its full decode");
        }
    }
    let _ = std::fs::remove_dir_all(&d);
}
