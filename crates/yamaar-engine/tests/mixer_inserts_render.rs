//! Beat Lab Mixer Inserts in the render: an audio clip routed through Insert N is processed by the strip of the track that carries N.
use yamaar_engine::{render_project, MemorySources, RenderSettings};
use yamaar_media::AudioBuffer;
use yamaar_model::inserts::assign_clip_insert;
use yamaar_model::{Clip, Project, Track, TrackKind};

const SR: u32 = 48000;

fn tone_project() -> Project {
    let mut p = Project::new("ins", "Inserts");
    p.settings.bpm = 120.0;
    // track 1: the clip's own track; track 2: the strip that carries Insert 1
    p.tracks.push(Track::new(1, "Audio", TrackKind::Audio));
    p.tracks.push(Track::new(2, "Insert 1", TrackKind::Audio));
    let mut c = Clip::new_audio(10, 1, "tone", 0.0, 4.0); // 4 beats = 2 s at 120 bpm
    c.name = "tone".into();
    p.clips.push(c);
    p
}

fn sources() -> MemorySources {
    let mut s = MemorySources::new();
    let frames = (SR as usize) * 2;
    let mut ch = vec![0.0f32; frames];
    for (i, v) in ch.iter_mut().enumerate() {
        *v = 0.5 * (i as f32 * 0.05).sin();
    }
    s.insert(
        "tone",
        AudioBuffer {
            sample_rate: SR,
            channels: vec![ch.clone(), ch],
        },
    );
    s
}

fn rms(p: &Project) -> f64 {
    let r = render_project(
        p,
        &sources(),
        &RenderSettings {
            sample_rate: SR,
            tail_seconds: 0.0,
            ..Default::default()
        },
    );
    let v = &r.audio.channels[0];
    (v.iter().map(|x| (*x as f64).powi(2)).sum::<f64>() / v.len().max(1) as f64).sqrt()
}

fn set_muted(p: &mut Project, id: i64, muted: bool) {
    p.tracks.iter_mut().find(|t| t.id == id).unwrap().mute = muted;
}

#[test]
fn a_clip_routed_through_an_insert_is_processed_by_that_insert_strip() {
    let mut p = tone_project();
    let plain = rms(&p);
    assert!(plain > 0.05, "the tone is audible: {plain}");

    // route the clip through Insert 1 (track 2 carries it)
    p.tracks[1].insert_number = 1;
    assign_clip_insert(&mut p, 10, 1).unwrap();
    let routed = rms(&p);
    assert!(
        (routed - plain).abs() < plain * 1e-6,
        "routing through an open strip changes the sound: {routed} vs {plain}"
    );

    // the strip of Insert 1 is muted: the clip is silent (it no longer reaches the output on its own track)
    set_muted(&mut p, 2, true);
    assert!(
        rms(&p) < 1e-9,
        "a clip routed through a muted Insert still plays"
    );
}

#[test]
fn a_clip_without_an_insert_ignores_the_insert_strip() {
    let mut p = tone_project();
    p.tracks[1].insert_number = 1;
    set_muted(&mut p, 2, true);
    assert!(
        rms(&p) > 0.05,
        "a clip with no Insert must not follow another track's Insert strip"
    );
}

#[test]
fn an_insert_route_round_trips_through_the_project_file_text() {
    let mut p = tone_project();
    p.tracks[0].insert_number = 3;
    assign_clip_insert(&mut p, 10, 3).unwrap();
    let back = Project::from_value(&p.to_value()).unwrap();
    assert_eq!(back.clips[0].insert_index, 3);
    assert_eq!(back.tracks[0].insert_number, 3);
    // a second save and load gives the same project (the first load fills in the raw bookkeeping)
    assert_eq!(Project::from_value(&back.to_value()).unwrap(), back);
}
