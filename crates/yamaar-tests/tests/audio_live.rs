//! CP05: live engine, transport behaviour, buffer handling and device errors (software back-end + ALSA `null` device).
mod common;
use common::*;
use yamaar_audio_io::manual::ManualBackend;
use yamaar_audio_io::{
    AudioBackend, AudioError, LiveSession, NoteEvent, StreamConfig, TransportState,
};
use yamaar_engine::{render_project, MemorySources, RenderSettings, Renderer};
use yamaar_model::{Clip, ClipKind, EffectKind, Note, Project, Track, TrackKind};

const RATE: u32 = FS;

fn settings() -> RenderSettings {
    RenderSettings {
        sample_rate: RATE,
        tail_seconds: 0.0,
        ..Default::default()
    }
}

/// 2 s project: a 220 Hz sine on an audio track (with EQ + reverb), plus a MIDI chord.
fn project() -> (Project, MemorySources) {
    let src = sine(220.0, 0.4, 96000, RATE);
    let mut srcs = MemorySources::new();
    srcs.insert("a", stereo(src.clone(), src));
    let mut p = base_project();
    add_audio_track(&mut p, 1, "a", 4.0);
    p.tracks[1].effects.push(eq_effect(7, |_| {}));
    p.tracks[1]
        .effects
        .push(effect(8, EffectKind::Reverb, "reverb"));
    p.tracks.push(Track::new(2, "Keys", TrackKind::Midi));
    let mut c = Clip::new_audio(30, 2, "", 0.0, 4.0);
    c.kind = ClipKind::Midi;
    c.notes = vec![
        Note {
            id: 1,
            pitch: 60,
            velocity: 100.0,
            start: 0.5,
            length: 1.5,
            raw: yamaar_core::Obj::new(),
        },
        Note {
            id: 2,
            pitch: 67,
            velocity: 90.0,
            start: 1.0,
            length: 1.0,
            raw: yamaar_core::Obj::new(),
        },
    ]
    .into();
    p.clips.push(c);
    (p, srcs)
}

fn session(
    backend: &ManualBackend,
    p: &Project,
    srcs: &MemorySources,
    channels: u16,
) -> LiveSession {
    let r = Renderer::new_shared(p, srcs, &settings());
    let cfg = StreamConfig {
        sample_rate: RATE,
        channels,
        period_frames: 256,
    };
    let mut s = LiveSession::open(backend, None, cfg, Some(r)).unwrap();
    s.start().unwrap();
    s
}

/// Pull from the manual stream's callback directly (no device thread, fully deterministic).
fn pull(backend: &ManualBackend, frames: usize, buffer: usize, channels: usize) -> Vec<f32> {
    let cb = backend.last.lock().unwrap().clone().unwrap();
    let mut cb = cb.lock().unwrap();
    let mut all = vec![0.0f32; frames * channels];
    let mut done = 0;
    while done < frames {
        let n = buffer.min(frames - done);
        cb.process(&mut all[done * channels..(done + n) * channels], channels);
        done += n;
    }
    all
}

fn left(x: &[f32], ch: usize) -> Vec<f32> {
    x.chunks(ch).map(|f| f[0]).collect()
}

#[test]
fn stopped_transport_is_silent_and_does_not_move() {
    let (p, srcs) = project();
    let be = ManualBackend::default();
    let s = session(&be, &p, &srcs, 2);
    let out = pull(&be, 4000, 256, 2);
    assert!(out.iter().all(|x| *x == 0.0));
    assert_eq!(s.control.transport.state(), TransportState::Stopped);
    assert_eq!(s.control.transport.rendered_position(), 0);
    assert_eq!(s.control.transport.callbacks(), 4000 / 256 + 1);
    assert_eq!(s.control.transport.take_peaks(), (0.0, 0.0));
}

#[test]
fn live_playback_equals_offline_render_after_the_start_fade_for_every_buffer_size() {
    let (p, srcs) = project();
    let offline = render_project(&p, &srcs, &settings()).audio;
    let want = &offline.channels[0];
    for buffer in [64usize, 333, 512, 1024, 4096] {
        let be = ManualBackend::default();
        let s = session(&be, &p, &srcs, 2);
        s.control.transport.play();
        let out = left(&pull(&be, 48000, buffer, 2), 2);
        assert_eq!(s.control.transport.state(), TransportState::Playing);
        for k in 0..240 {
            assert!(
                (out[k] - want[k] * (k as f32 + 1.0) / 240.0).abs() < 1e-6,
                "fade k={k} buffer={buffer}"
            );
        }
        let worst = (240..48000)
            .map(|k| (out[k] - want[k]).abs())
            .fold(0.0, f32::max);
        assert!(worst < 1e-6, "buffer {buffer}: worst {worst}");
        assert_eq!(s.control.transport.rendered_position(), 48000);
    }
}

#[test]
fn pause_fades_without_a_click_freezes_and_resumes_in_place() {
    let (p, srcs) = project();
    let offline = render_project(&p, &srcs, &settings()).audio.channels[0].clone();
    let be = ManualBackend::default();
    let s = session(&be, &p, &srcs, 2);
    s.control.transport.play();
    let a = left(&pull(&be, 20000, 256, 2), 2);
    s.control.transport.pause();
    let b = left(&pull(&be, 2000, 256, 2), 2);
    // the fade-out takes ≤ 5 ms (240 frames) and ends at exact silence
    assert!(b[300..].iter().all(|x| *x == 0.0));
    let step = (0..239)
        .map(|k| (b[k + 1] - b[k]).abs())
        .fold(0.0, f32::max);
    assert!(
        step < 0.05,
        "no click: largest step {step} (a 0.4-amplitude jump would be ~0.4)"
    );
    assert_eq!(s.control.transport.state(), TransportState::Paused);
    let frozen = s.control.transport.rendered_position();
    assert!((20000..20000 + 512).contains(&frozen), "{frozen}");
    let silent = pull(&be, 1000, 256, 2);
    assert!(silent.iter().all(|x| *x == 0.0));
    assert_eq!(
        s.control.transport.rendered_position(),
        frozen,
        "position frozen while paused"
    );
    s.control.transport.play();
    let c = left(&pull(&be, 6000, 256, 2), 2);
    // after the fade-in, audio continues exactly where it paused
    let at = frozen as usize;
    let worst = (300..6000)
        .map(|k| (c[k] - offline[at + k]).abs())
        .fold(0.0, f32::max);
    assert!(worst < 1e-5, "resume mismatch {worst}");
    let _ = a;
}

#[test]
fn stop_returns_to_start_and_replays_identically() {
    let (p, srcs) = project();
    let be = ManualBackend::default();
    let s = session(&be, &p, &srcs, 2);
    s.control.transport.play();
    let first = left(&pull(&be, 30000, 512, 2), 2);
    s.control.transport.stop();
    pull(&be, 1000, 512, 2);
    assert_eq!(s.control.transport.state(), TransportState::Stopped);
    assert_eq!(s.control.transport.rendered_position(), 0);
    s.control.transport.play();
    let second = left(&pull(&be, 30000, 512, 2), 2);
    assert_eq!(
        first, second,
        "effects were reset, so the second pass is bit-identical"
    );
}

#[test]
fn seek_while_playing_jumps_with_a_fade_and_lands_on_the_right_audio() {
    // no effects here: effect state is (correctly) reset by a seek, so only a dry project can match the offline render exactly
    let (mut p, srcs) = project();
    p.tracks[1].effects.clear();
    let offline = render_project(&p, &srcs, &settings()).audio.channels[0].clone();
    let be = ManualBackend::default();
    let s = session(&be, &p, &srcs, 2);
    s.control.transport.play();
    pull(&be, 5000, 256, 2);
    s.control.transport.seek(60000);
    let out = left(&pull(&be, 4000, 256, 2), 2);
    let landed = out.iter().position(|x| *x == 0.0).unwrap_or(0); // fade-out reaches exact silence
    assert!(landed < 600);
    // after the fade-in the signal equals the offline render at the sought position
    let pos_after = s.control.transport.rendered_position();
    assert!(pos_after > 60000 && pos_after < 60000 + 4000);
    let start = 4000 - (pos_after - 60000) as usize;
    let k0 = start + 400;
    let worst = (k0..4000)
        .map(|k| (out[k] - offline[60000 + (k - start)]).abs())
        .fold(0.0, f32::max);
    assert!(worst < 1e-5, "{worst}");
    // seeking while stopped moves the playhead immediately
    s.control.transport.stop();
    pull(&be, 1000, 256, 2);
    s.control.transport.seek(12345);
    pull(&be, 256, 256, 2);
    assert_eq!(s.control.transport.rendered_position(), 12345);
}

#[test]
fn project_end_stops_the_transport_and_loop_wraps() {
    let (p, srcs) = project();
    let be = ManualBackend::default();
    let s = session(&be, &p, &srcs, 2);
    s.control.transport.play();
    pull(&be, 48000 + 2000, 512, 2); // project is 2 s = 96000 frames? (4 beats at 120 bpm = 2 s)
    assert_eq!(s.control.transport.state(), TransportState::Playing);
    pull(&be, 60000, 512, 2);
    assert_eq!(s.control.transport.state(), TransportState::Stopped);
    // loop 1 s .. 1.5 s
    let be = ManualBackend::default();
    let s = session(&be, &p, &srcs, 2);
    s.control
        .transport
        .send(yamaar_audio_io::Command::LoopStart(48000));
    s.control
        .transport
        .send(yamaar_audio_io::Command::LoopEnd(72000));
    s.control
        .transport
        .send(yamaar_audio_io::Command::LoopEnabled(true));
    s.control.transport.seek(48000);
    s.control.transport.play();
    for _ in 0..40 {
        pull(&be, 4096, 300, 2);
        let pos = s.control.transport.rendered_position();
        assert!(
            (48000..=72000).contains(&pos),
            "position {pos} escaped the loop"
        );
        assert_eq!(s.control.transport.state(), TransportState::Playing);
    }
}

#[test]
fn channel_mapping_and_odd_buffers() {
    let (p, srcs) = project();
    let want = render_project(&p, &srcs, &settings()).audio;
    // mono: (l + r) / 2
    let be = ManualBackend::default();
    let s = session(&be, &p, &srcs, 1);
    s.control.transport.play();
    let mono = pull(&be, 8000, 77, 1);
    for k in 1000..8000 {
        let m = 0.5 * (want.channels[0][k] + want.channels[1][k]);
        assert!((mono[k] - m).abs() < 1e-6, "k={k}");
    }
    // 6 channels: front pair carries audio, the rest is silent
    let be = ManualBackend::default();
    let s = session(&be, &p, &srcs, 6);
    s.control.transport.play();
    let six = pull(&be, 4000, 999, 6);
    for f in six.chunks(6).skip(1000) {
        assert_eq!(&f[2..], &[0.0, 0.0, 0.0, 0.0]);
    }
    assert!(six
        .chunks(6)
        .any(|f| f[0].abs() > 0.01 && f[1].abs() > 0.01));
}

#[test]
fn output_is_always_finite_and_within_full_scale() {
    let src = vec![0.9f32; 48000];
    let mut srcs = MemorySources::new();
    srcs.insert("a", stereo(src.clone(), src));
    let mut p = base_project();
    add_audio_track(&mut p, 1, "a", 2.0);
    p.tracks[1].volume = 2.0; // +6 dB → 1.8 before the master
    let be = ManualBackend::default();
    let s = session(&be, &p, &srcs, 2);
    s.control.transport.play();
    let out = pull(&be, 10000, 500, 2);
    assert!(out.iter().all(|x| x.is_finite() && x.abs() <= 1.0));
    assert_eq!(out[9999 * 2], 1.0, "clamped, not wrapped");
    let (pl, pr) = s.control.transport.take_peaks();
    assert_eq!((pl, pr), (1.0, 1.0));
}

#[test]
fn live_notes_play_with_the_transport_stopped_and_release_to_silence() {
    let be = ManualBackend::default();
    let cfg = StreamConfig {
        sample_rate: RATE,
        channels: 2,
        period_frames: 256,
    };
    let mut s = LiveSession::open(&be, None, cfg, None).unwrap(); // instrument only, no project
    s.start().unwrap();
    assert!(pull(&be, 512, 256, 2).iter().all(|x| *x == 0.0));
    assert!(s.control.notes.note_on(69, 110));
    let on = left(&pull(&be, 4800, 256, 2), 2);
    assert!(on.iter().any(|x| x.abs() > 0.05));
    assert_eq!(
        s.control.transport.state(),
        TransportState::Stopped,
        "notes do not need the transport"
    );
    s.control.notes.note_off(69);
    let off = left(&pull(&be, 4800, 256, 2), 2);
    assert!(
        off[2000..].iter().all(|x| *x == 0.0),
        "30 ms release, then silence"
    );
    let _ = NoteEvent::AllOff;
    // notes mix on top of a playing project
    let (p, srcs) = project();
    let be = ManualBackend::default();
    let s = session(&be, &p, &srcs, 2);
    s.control.transport.play();
    let base = left(&pull(&be, 9600, 512, 2), 2);
    let be2 = ManualBackend::default();
    let s2 = session(&be2, &p, &srcs, 2);
    s2.control.transport.play();
    s2.control.notes.note_on(72, 100);
    let with = left(&pull(&be2, 9600, 512, 2), 2);
    assert!(base.iter().zip(&with).any(|(a, b)| (a - b).abs() > 0.01));
}

#[test]
fn playhead_accounts_for_device_latency() {
    let (p, srcs) = project();
    let be = ManualBackend::default();
    let mut s = session(&be, &p, &srcs, 2);
    s.control.transport.play();
    pull(&be, 24000, 256, 2);
    assert_eq!(s.control.transport.audible_position(), 24000);
    assert!(s.update().is_none()); // manual stream reports 2 periods of latency
    assert_eq!(s.control.transport.latency_frames(), 512);
    assert_eq!(s.control.transport.audible_position(), 24000 - 512);
    assert!(
        (s.control.transport.audible_beats(120.0) - (24000.0 - 512.0) / 48000.0 * 2.0).abs() < 1e-9
    );
    s.control.transport.pause();
    pull(&be, 2000, 256, 2);
    let rendered = s.control.transport.rendered_position();
    assert_eq!(
        s.control.transport.audible_position(),
        rendered,
        "nothing queued while paused"
    );
}

#[test]
fn device_errors_are_reported_not_hidden() {
    let (p, srcs) = project();
    let r = || Some(Renderer::new_shared(&p, &srcs, &settings()));
    let cfg = StreamConfig {
        sample_rate: RATE,
        channels: 2,
        period_frames: 256,
    };
    let be = ManualBackend::default();
    assert!(matches!(
        LiveSession::open(&be, Some("nope"), cfg, r()),
        Err(AudioError::DeviceNotFound(_))
    ));
    assert!(matches!(
        LiveSession::open(
            &be,
            None,
            StreamConfig {
                sample_rate: 22050,
                ..cfg
            },
            None
        ),
        Err(AudioError::InvalidConfig(_))
    ));
    assert!(matches!(
        LiveSession::open(
            &be,
            None,
            StreamConfig {
                channels: 16,
                ..cfg
            },
            r()
        ),
        Err(AudioError::InvalidConfig(_))
    ));
    assert!(matches!(
        LiveSession::open(&be, None, StreamConfig { channels: 0, ..cfg }, r()),
        Err(AudioError::InvalidConfig(_))
    ));
    assert!(matches!(
        LiveSession::open(
            &be,
            None,
            StreamConfig {
                period_frames: 1,
                ..cfg
            },
            r()
        ),
        Err(AudioError::InvalidConfig(_))
    ));
    // project rendered at another rate than the stream
    let other = Renderer::new_shared(
        &p,
        &srcs,
        &RenderSettings {
            sample_rate: 44100,
            ..Default::default()
        },
    );
    assert!(matches!(
        LiveSession::open(&be, None, cfg, Some(other)),
        Err(AudioError::InvalidConfig(_))
    ));
    let busy = ManualBackend {
        fail_open: Some(AudioError::OpenFailed("device busy".into())),
        ..ManualBackend::default()
    };
    assert_eq!(
        LiveSession::open(&busy, None, cfg, r()).err(),
        Some(AudioError::OpenFailed("device busy".into()))
    );
    let none = ManualBackend {
        devices: vec![],
        ..ManualBackend::default()
    };
    assert!(matches!(
        LiveSession::open(&none, None, cfg, r()),
        Err(AudioError::DeviceNotFound(_))
    ));
    assert_eq!(be.list_devices().unwrap().len(), 2);
}

#[cfg(target_os = "linux")]
mod alsa {
    use super::*;
    use yamaar_audio_io::alsa::AlsaBackend;

    fn backend_available() -> bool {
        AlsaBackend::new().list_devices().is_ok()
    }

    /// The ALSA `null` device accepts a capture stream with any number of channels, so it offers the most we allow.
    /// A missing device is a typed error. (Real sound cards: not tried.)
    #[test]
    fn capture_channel_names_follow_the_device_like_the_originals_alsa() {
        if !backend_available() {
            eprintln!("libasound not present: skipped");
            return;
        }
        let names = AlsaBackend::new()
            .input_channel_names(Some("null"))
            .unwrap();
        assert!(!names.is_empty() && names.len() <= 32, "{names:?}");
        assert_eq!(names[0], "channel 1");
        assert_eq!(names[names.len() - 1], format!("channel {}", names.len()));
        let err = AlsaBackend::new()
            .input_channel_names(Some("definitely_not_a_device"))
            .unwrap_err();
        assert!(
            matches!(
                err,
                AudioError::OpenFailed(_) | AudioError::DeviceNotFound(_)
            ),
            "{err:?}"
        );
    }

    #[test]
    fn enumeration_lists_the_null_device_and_errors_are_typed() {
        if !backend_available() {
            eprintln!("libasound not present: skipped");
            return;
        }
        let devs = AlsaBackend::new().list_devices().unwrap();
        assert!(devs.iter().any(|d| d.id == "null"), "{devs:?}");
        let cfg = StreamConfig {
            sample_rate: RATE,
            channels: 2,
            period_frames: 256,
        };
        let err = AlsaBackend::new()
            .open_output(Some("definitely_not_a_device"), cfg, Box::new(Silent))
            .err()
            .unwrap();
        assert!(matches!(err, AudioError::DeviceNotFound(_)), "{err:?}");
        let err = AlsaBackend::new()
            .open_output(
                None,
                StreamConfig {
                    sample_rate: 1,
                    ..cfg
                },
                Box::new(Silent),
            )
            .err()
            .unwrap();
        assert!(matches!(err, AudioError::InvalidConfig(_)));
    }

    struct Silent;
    impl yamaar_audio_io::AudioCallback for Silent {
        fn process(&mut self, out: &mut [f32], _c: usize) {
            out.fill(0.0);
        }
    }

    struct CountFrames(std::sync::Arc<std::sync::atomic::AtomicU64>);
    impl yamaar_audio_io::InputCallback for CountFrames {
        fn process(&mut self, input: &[f32], channels: usize) {
            self.0.fetch_add(
                (input.len() / channels) as u64,
                std::sync::atomic::Ordering::Relaxed,
            );
        }
    }

    #[test]
    fn a_real_alsa_capture_stream_delivers_periods_from_the_null_device() {
        use std::sync::atomic::Ordering::Relaxed;
        if !backend_available() {
            return;
        }
        let cfg = StreamConfig {
            sample_rate: RATE,
            channels: 2,
            period_frames: 256,
        };
        let frames = std::sync::Arc::new(std::sync::atomic::AtomicU64::new(0));
        let mut s = AlsaBackend::new()
            .open_input(Some("null"), cfg, Box::new(CountFrames(frames.clone())))
            .unwrap();
        assert_eq!(s.config(), cfg);
        std::thread::sleep(std::time::Duration::from_millis(30));
        assert_eq!(frames.load(Relaxed), 0, "nothing is read before start");
        s.start().unwrap();
        let t = std::time::Instant::now();
        while frames.load(Relaxed) < 256 * 20 && t.elapsed().as_secs() < 10 {
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        assert!(frames.load(Relaxed) >= 256 * 20, "no audio arrived");
        assert_eq!(frames.load(Relaxed) % 256, 0, "whole periods only");
        assert!(s.take_error().is_none());
        s.stop().unwrap();
        drop(s); // closes the PCM and joins the thread
        let err = AlsaBackend::new()
            .open_input(
                Some("definitely_not_a_device"),
                cfg,
                Box::new(CountFrames(frames)),
            )
            .err()
            .unwrap();
        assert!(matches!(err, AudioError::DeviceNotFound(_)), "{err:?}");
    }

    #[test]
    fn a_real_alsa_stream_runs_the_live_engine_through_the_null_device() {
        if !backend_available() {
            return;
        }
        // the null PCM has no clock; keep the pump thread at normal priority so the timing below stays as designed
        std::env::set_var("YAMAAR_RT_PRIORITY", "0");
        let (p, srcs) = project();
        let r = Renderer::new_shared(&p, &srcs, &settings());
        let cfg = StreamConfig {
            sample_rate: RATE,
            channels: 2,
            period_frames: 256,
        };
        let mut s = LiveSession::open(&AlsaBackend::new(), Some("null"), cfg, Some(r)).unwrap();
        s.start().unwrap();
        s.control.transport.play();
        let t = std::time::Instant::now();
        while s.control.transport.rendered_position() < 20000 && t.elapsed().as_secs() < 10 {
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        assert!(
            s.control.transport.rendered_position() >= 20000,
            "ALSA thread did not drive the engine"
        );
        assert!(s.update().is_none());
        s.control.transport.pause();
        std::thread::sleep(std::time::Duration::from_millis(100));
        assert_eq!(s.control.transport.state(), TransportState::Paused);
        let (pl, _) = s.control.transport.take_peaks();
        assert!(pl > 0.0, "real audio reached the device");
        drop(s); // closes the PCM and joins the thread
    }
}

#[test]
fn every_track_reports_its_own_post_fader_peak_and_goes_quiet_when_stopped() {
    let loud = vec![0.8f32; 48000];
    let quiet = vec![0.2f32; 48000];
    let mut srcs = MemorySources::new();
    srcs.insert("loud", stereo(loud.clone(), loud));
    srcs.insert("quiet", stereo(quiet.clone(), quiet));
    let mut p = base_project();
    add_audio_track(&mut p, 1, "loud", 2.0);
    add_audio_track(&mut p, 2, "quiet", 2.0);
    let be = ManualBackend::default();
    let s = session(&be, &p, &srcs, 2);
    s.control.transport.play();
    pull(&be, 12000, 500, 2);
    let mut peaks = Vec::new();
    s.control.transport.take_track_peaks(&mut peaks);
    let of = |id: i64| peaks.iter().find(|p| p.0 == id).map(|p| (p.1, p.2));
    let (loud_l, _) = of(1).expect("track 1 is metered");
    let (quiet_l, _) = of(2).expect("track 2 is metered");
    assert!(
        loud_l > 3.0 * quiet_l && quiet_l > 0.0,
        "{loud_l} {quiet_l}"
    );
    // read-and-clear: with nothing rendered since, the next read is silent
    s.control.transport.stop();
    pull(&be, 48000, 500, 2);
    s.control.transport.take_track_peaks(&mut peaks);
    let _ = pull(&be, 2000, 500, 2);
    s.control.transport.take_track_peaks(&mut peaks);
    assert!(peaks.iter().all(|p| p.1 == 0.0 && p.2 == 0.0), "{peaks:?}");
}

#[test]
fn an_effect_reports_input_output_peaks_and_compressor_gain_reduction() {
    let loud = vec![0.8f32; 48000];
    let mut srcs = MemorySources::new();
    srcs.insert("loud", stereo(loud.clone(), loud));
    let mut p = base_project();
    add_audio_track(&mut p, 1, "loud", 2.0);
    let mut comp = effect(10, EffectKind::Compressor, "compressor");
    comp.params[yamaar_dsp::params::COMP_THRESHOLD] = 0.0; // lowest threshold
    comp.params[yamaar_dsp::params::COMP_RATIO] = 1.0; // highest ratio
    p.tracks[1].effects.push(comp);
    let be = ManualBackend::default();
    let s = session(&be, &p, &srcs, 2);
    s.control.transport.play();
    pull(&be, 24000, 500, 2);
    let mut fx = Vec::new();
    s.control.transport.take_fx_peaks(&mut fx);
    let (track, index, inp, out, gr) = *fx.first().expect("the compressor is metered");
    assert_eq!((track, index), (1, 0));
    assert!((inp - 0.8).abs() < 1e-3, "{inp}");
    assert!(out < inp, "compressed: {out} < {inp}");
    assert!(gr > 3.0, "gain reduction {gr} dB");
}
