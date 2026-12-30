//! ADR-0016 playback blocker: a Sample channel's file must travel the application's REAL path, project -> app loader ->
//! engine renderer, and be heard. The asset loaders used to decode only the assets some clip uses, and a sample channel's
//! asset has no clip, so it was never read and the channel rendered silent. Nothing here puts an audio buffer into the
//! renderer by hand: the project is made with the typed command the Dashboard uses (`AddSampleChannel`), the audio comes off
//! disk through `load_assets` / `load_assets_live`, and the renderers are the offline and the live (shared) ones.
use std::path::{Path, PathBuf};
use yamaar_app::assets::{load_assets, load_assets_live};
use yamaar_core::Value as V;
use yamaar_edit::manager::{ProjectCommand as C, ProjectManager};
use yamaar_engine::{render_project, RenderSettings, Renderer, SourceProvider};
use yamaar_media::{wav, AudioBuffer, SampleFormat};
use yamaar_model::{Asset, Clip, ClipKind, Project, Track, TrackKind};

const SR: u32 = 48000;

fn dir(tag: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("yamaar-app-sample-ch-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}

/// A mono Float32 WAV of `frames` frames, every frame `value`.
fn write_flat(path: &Path, value: f32, frames: usize) {
    let mut b = AudioBuffer::new(SR, 1, frames);
    for v in b.channels[0].iter_mut() {
        *v = value;
    }
    std::fs::write(path, wav::write(&b, SampleFormat::Float32, None).unwrap()).unwrap();
}

fn asset(id: &str, path: &Path, channels: i64) -> Asset {
    Asset {
        id: id.into(),
        storage: "absolute".into(),
        path: path.to_string_lossy().into_owned(),
        relative_path: String::new(),
        sample_rate: SR as f64,
        duration_seconds: 0.1,
        channels,
        raw: yamaar_core::Obj::new(),
    }
}

/// A project the way the Dashboard makes it: a Master, a Pattern track whose one pattern fires channel 1 on step 0, and the
/// Sample channel (and its asset) added through `AddSampleChannel`, the same typed command "Add to Beat Station" sends.
fn project_with_sample_channel(sample: &Path) -> Project {
    let mut p = Project::new("p", "p");
    p.settings.bpm = 120.0; // one beat = 0.5 s
    p.tracks.push(Track::new(100, "Master", TrackKind::Master));
    p.tracks.push(Track::new(3, "Pattern", TrackKind::Pattern));
    let mut m = ProjectManager::new(p);
    m.apply(C::AddSampleChannel {
        name: "Kick".into(),
        colour: 0xff80cbc4,
        asset: asset("asset-1", sample, 1),
    })
    .expect("the sample channel is added");
    let mut p = m.project().clone();

    // the pattern: step 0 of channel 1 (the channel `AddSampleChannel` just made)
    let mut row = yamaar_core::Obj::new();
    row.set("channelId", V::Num(1.0));
    row.set(
        "steps",
        V::Arr(vec![V::Arr(vec![
            V::Num(0.0),
            V::Num(100.0),
            V::Bool(true),
        ])]),
    );
    let mut pattern = yamaar_core::Obj::new();
    pattern.set("id", V::Num(1.0));
    pattern.set("steps", V::Num(16.0));
    pattern.set("rows", V::Arr(vec![V::Obj(row)]));
    let mut rack = p
        .raw
        .get("rack")
        .and_then(|v| v.as_obj())
        .cloned()
        .expect("the command made the rack");
    rack.set("patterns", V::Arr(vec![V::Obj(pattern)]));
    p.raw.set("rack", V::Obj(rack));
    let mut pc = Clip::new_audio(1, 3, "", 0.0, 4.0);
    pc.kind = ClipKind::Pattern;
    pc.raw.set("patternId", V::Num(1.0));
    p.clips.push(pc);
    p
}

fn settings() -> RenderSettings {
    RenderSettings {
        sample_rate: SR,
        tail_seconds: 0.0,
        ..Default::default()
    }
}

fn peak(v: &[f32]) -> f32 {
    v.iter().fold(0.0f32, |m, x| m.max(x.abs()))
}

#[test]
fn both_loaders_read_a_sample_channels_asset_and_still_skip_an_asset_nothing_uses() {
    let d = dir("loaders");
    write_flat(&d.join("kick.wav"), 0.5, 4800);
    write_flat(&d.join("clip.wav"), 0.25, 4800);
    write_flat(&d.join("stray.wav"), 0.75, 4800);
    let mut p = project_with_sample_channel(&d.join("kick.wav"));
    // an audio clip's asset (the pre-existing rule) and an asset nothing at all uses
    p.assets.push(asset("clip-a", &d.join("clip.wav"), 1));
    p.assets.push(asset("stray", &d.join("stray.wav"), 1));
    p.tracks.push(Track::new(4, "Audio", TrackKind::Audio));
    p.clips.push(Clip::new_audio(2, 4, "clip-a", 0.0, 1.0));

    let (mem, rep) = load_assets(&p, &d, None);
    assert!(rep.problems.is_empty(), "{:?}", rep.problems);
    assert_eq!(
        rep.loaded, 2,
        "the sample channel's file and the clip's file"
    );
    assert!(
        mem.audio("asset-1").is_some(),
        "load_assets reads the sample channel's asset"
    );
    assert!(mem.audio("clip-a").is_some(), "a clip's asset still loads");
    assert!(
        mem.audio("stray").is_none(),
        "an asset nothing uses is still not read"
    );

    let (live, rep) = load_assets_live(&p, &d, None);
    assert!(rep.problems.is_empty(), "{:?}", rep.problems);
    assert_eq!(rep.loaded, 2);
    assert!(
        live.audio("asset-1").is_some(),
        "load_assets_live reads the sample channel's asset"
    );
    assert!(live.audio("clip-a").is_some());
    assert!(live.audio("stray").is_none());
    let _ = std::fs::remove_dir_all(&d);
}

#[test]
fn a_sample_channel_is_heard_through_load_assets_and_the_offline_renderer() {
    let d = dir("offline");
    write_flat(&d.join("kick.wav"), 0.5, 4800); // 0.1 s
    let p = project_with_sample_channel(&d.join("kick.wav"));
    let (srcs, rep) = load_assets(&p, &d, None);
    assert!(rep.problems.is_empty(), "{:?}", rep.problems);

    let r = render_project(&p, &srcs, &settings());
    assert!(r.warnings.is_empty(), "{:?}", r.warnings);
    let out = &r.audio.channels[0];
    assert!(
        peak(&out[..4800]) > 0.05,
        "the hit is audible while the sample plays (peak {})",
        peak(&out[..4800])
    );
    assert!(
        peak(&out[SR as usize / 2..]) < 1e-6,
        "silence once the 0.1 s sample has ended"
    );
    let _ = std::fs::remove_dir_all(&d);
}

#[test]
fn a_sample_channel_is_heard_through_load_assets_live_and_the_shared_renderer() {
    let d = dir("live");
    write_flat(&d.join("kick.wav"), 0.5, 4800);
    let p = project_with_sample_channel(&d.join("kick.wav"));
    let (live, rep) = load_assets_live(&p, &d, None);
    assert!(rep.problems.is_empty(), "{:?}", rep.problems);

    // the renderer the live engine runs (`new_shared`), pulled the way the audio callback pulls it
    let mut r = Renderer::new_shared(&p, &live, &settings());
    assert!(r.warnings.is_empty(), "{:?}", r.warnings);
    let (mut l, mut rt) = (vec![0.0f32; 4096], vec![0.0f32; 4096]);
    r.render_chunk(r.start_frame, 4096, &mut l, &mut rt);
    assert!(peak(&l) > 0.05, "left is audible (peak {})", peak(&l));
    assert!(peak(&rt) > 0.05, "right is audible (peak {})", peak(&rt));
    let _ = std::fs::remove_dir_all(&d);
}

#[test]
fn live_and_offline_play_the_same_sample_channel_identically() {
    let d = dir("parity");
    write_flat(&d.join("kick.wav"), 0.5, 4800);
    let p = project_with_sample_channel(&d.join("kick.wav"));
    let (mem, _) = load_assets(&p, &d, None);
    let (live, _) = load_assets_live(&p, &d, None);
    let off = render_project(&p, &mem, &settings());
    let mut r = Renderer::new_shared(&p, &live, &settings());
    // pulled in 1024-frame blocks, as the audio callback pulls it
    let mut l = vec![0.0f32; 4800];
    for start in (0..4800).step_by(1024) {
        let n = (4800 - start).min(1024);
        let (mut bl, mut br) = (vec![0.0f32; n], vec![0.0f32; n]);
        r.render_chunk(r.start_frame + start as i64, n, &mut bl, &mut br);
        l[start..start + n].copy_from_slice(&bl);
    }
    let off_l = &off.audio.channels[0][..4800];
    let worst = off_l
        .iter()
        .zip(&l)
        .fold(0.0f32, |m, (a, b)| m.max((a - b).abs()));
    assert!(
        worst < 1e-5,
        "live and offline agree frame for frame (worst difference {worst} at frame {:?}; first/last audible live {:?}/{:?}, offline {:?}/{:?})",
        off_l.iter().zip(&l).position(|(a, b)| (a - b).abs() >= 1e-5),
        l.iter().position(|x| x.abs() > 1e-6),
        l.iter().rposition(|x| x.abs() > 1e-6),
        off_l.iter().position(|x| x.abs() > 1e-6),
        off_l.iter().rposition(|x| x.abs() > 1e-6)
    );
    let _ = std::fs::remove_dir_all(&d);
}

#[test]
fn a_project_with_clips_and_a_sample_channel_plays_both() {
    let d = dir("mixed");
    write_flat(&d.join("kick.wav"), 0.5, 4800);
    write_flat(&d.join("clip.wav"), 0.25, 48000); // a 1 s audio clip, later in the song
    let mut p = project_with_sample_channel(&d.join("kick.wav"));
    p.assets.push(asset("clip-a", &d.join("clip.wav"), 1));
    p.tracks.push(Track::new(4, "Audio", TrackKind::Audio));
    p.clips.push(Clip::new_audio(2, 4, "clip-a", 2.0, 2.0)); // beat 2 = 1.0 s
    let (srcs, rep) = load_assets(&p, &d, None);
    assert!(rep.problems.is_empty(), "{:?}", rep.problems);
    let r = render_project(&p, &srcs, &settings());
    assert!(r.warnings.is_empty(), "{:?}", r.warnings);
    let out = &r.audio.channels[0];
    assert!(
        peak(&out[..4800]) > 0.05,
        "the sample channel plays at the start"
    );
    assert!(
        peak(&out[SR as usize + 100..SR as usize + 2000]) > 0.05,
        "the clip still plays at its own place"
    );
    let _ = std::fs::remove_dir_all(&d);
}

#[test]
fn a_missing_sample_file_is_reported_and_renders_silent_without_a_crash() {
    let d = dir("missing");
    write_flat(&d.join("kick.wav"), 0.5, 4800);
    let p = project_with_sample_channel(&d.join("kick.wav"));
    std::fs::remove_file(d.join("kick.wav")).unwrap();

    let (mem, rep) = load_assets(&p, &d, None);
    assert!(
        rep.problems.iter().any(|m| m.contains("asset-1")),
        "the missing file is reported, not skipped: {:?}",
        rep.problems
    );
    assert!(mem.audio("asset-1").is_none());
    let r = render_project(&p, &mem, &settings());
    assert!(
        r.warnings.iter().any(|w| w.contains("asset-1")),
        "the render names the silent channel's asset: {:?}",
        r.warnings
    );
    assert!(peak(&r.audio.channels[0]) < 1e-6, "silent, and it finished");

    let (live, rep) = load_assets_live(&p, &d, None);
    assert!(
        rep.problems.iter().any(|m| m.contains("asset-1")),
        "{:?}",
        rep.problems
    );
    let mut r = Renderer::new_shared(&p, &live, &settings());
    assert!(
        r.warnings.iter().any(|w| w.contains("asset-1")),
        "{:?}",
        r.warnings
    );
    let (mut l, mut rt) = (vec![0.0f32; 1024], vec![0.0f32; 1024]);
    r.render_chunk(r.start_frame, 1024, &mut l, &mut rt);
    assert!(peak(&l) < 1e-6 && peak(&rt) < 1e-6);
    let _ = std::fs::remove_dir_all(&d);
}

#[test]
fn an_invalid_sample_file_is_reported_and_renders_silent_without_a_crash() {
    let d = dir("invalid");
    // the file exists, has a .wav name, and is not audio
    std::fs::write(d.join("kick.wav"), b"this is not a RIFF file at all").unwrap();
    let p = project_with_sample_channel(&d.join("kick.wav"));

    let (mem, rep) = load_assets(&p, &d, None);
    assert!(
        rep.problems.iter().any(|m| m.contains("asset-1")),
        "an undecodable file is reported: {:?}",
        rep.problems
    );
    assert!(
        mem.audio("asset-1").is_none(),
        "nothing half-decoded is kept"
    );
    let r = render_project(&p, &mem, &settings());
    assert!(peak(&r.audio.channels[0]) < 1e-6, "silent, and it finished");

    let (live, rep) = load_assets_live(&p, &d, None);
    assert!(
        rep.problems.iter().any(|m| m.contains("asset-1")),
        "{:?}",
        rep.problems
    );
    let mut r = Renderer::new_shared(&p, &live, &settings());
    let (mut l, mut rt) = (vec![0.0f32; 1024], vec![0.0f32; 1024]);
    r.render_chunk(r.start_frame, 1024, &mut l, &mut rt);
    assert!(peak(&l) < 1e-6 && peak(&rt) < 1e-6);
    let _ = std::fs::remove_dir_all(&d);
}
