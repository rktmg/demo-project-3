//! ME-4 opt-in: a clip whose `audioEdit.antiAliasPitch` is set shifts its pitch up through the low-pass resampler, so a
//! tone that would land above Nyquist is removed instead of folding back. Without the key the cubic of the JUCE code is
//! used unchanged (`warp_reference.rs` keeps pinning that path).

use yamaar_core::{Obj, Value};
use yamaar_engine::clip_edit::ClipEdit;
use yamaar_engine::clip_edit_region::make_clip_edit;
use yamaar_media::AudioBuffer;

const RATE: u32 = 48_000;

fn tone(freq: f64, seconds: f64) -> AudioBuffer {
    let n = (seconds * f64::from(RATE)) as usize;
    let ch: Vec<f32> = (0..n)
        .map(|i| {
            (0.5 * (2.0 * std::f64::consts::PI * freq * i as f64 / f64::from(RATE)).sin()) as f32
        })
        .collect();
    AudioBuffer {
        sample_rate: RATE,
        channels: vec![ch.clone(), ch],
    }
}

fn rms(x: &[f32]) -> f64 {
    // skip the edges (stretch and filter start-up)
    let a = x.len() / 5;
    let b = x.len() - a;
    (x[a..b].iter().map(|v| f64::from(*v).powi(2)).sum::<f64>() / (b - a) as f64).sqrt()
}

fn octave_up(file: &AudioBuffer, aa: bool) -> AudioBuffer {
    let mut e = make_clip_edit(0.0, 1.0, 1.0);
    e.pitch_semitones = 12.0;
    e.anti_alias_pitch = aa;
    e.apply(file, 120.0).expect("audio")
}

#[test]
fn an_octave_up_of_an_18_khz_tone_aliases_with_the_cubic_and_not_with_the_low_pass() {
    let file = tone(18_000.0, 1.0);
    let cubic = octave_up(&file, false);
    let hq = octave_up(&file, true);
    let (rc, rh) = (rms(&cubic.channels[0]), rms(&hq.channels[0]));
    // 36 kHz folds to 12 kHz with the plain cubic; the low-pass removes it
    assert!(rc > 0.05, "the cubic path keeps an alias: rms {rc}");
    assert!(rh < rc * 0.1, "anti-aliased rms {rh} vs cubic {rc}");
}

#[test]
fn a_tone_well_below_nyquist_comes_through_both_paths() {
    let file = tone(1_000.0, 1.0);
    let (rc, rh) = (
        rms(&octave_up(&file, false).channels[0]),
        rms(&octave_up(&file, true).channels[0]),
    );
    assert!(rc > 0.2 && rh > 0.2, "cubic {rc} hq {rh}");
    assert!((rc - rh).abs() < 0.05, "cubic {rc} hq {rh}");
}

#[test]
fn the_flag_is_stored_only_when_set_and_reads_back() {
    let e = make_clip_edit(0.0, 1.0, 1.0);
    let mut raw = Obj::new();
    e.write_to_clip_raw(&mut raw);
    let ae = raw.get("audioEdit").and_then(Value::as_obj).unwrap();
    assert!(
        ae.get("antiAliasPitch").is_none(),
        "a JUCE-style edit gets no new key"
    );
    assert!(!ClipEdit::from_clip_raw(&raw).unwrap().anti_alias_pitch);

    let mut on = e.clone();
    on.anti_alias_pitch = true;
    on.write_to_clip_raw(&mut raw);
    assert!(ClipEdit::from_clip_raw(&raw).unwrap().anti_alias_pitch);
    // switched off again: the key stays (false), like other keys once written
    on.anti_alias_pitch = false;
    on.write_to_clip_raw(&mut raw);
    let back = ClipEdit::from_clip_raw(&raw).unwrap();
    assert!(!back.anti_alias_pitch);
}
