//! The metronome click (ported from `Engine/Metronome.h`): a short sine burst at every beat, higher and louder on the
//! first beat of a bar. A pure function of the frame, so the click is the same whatever the block size. It is mixed
//! after the master fader by `Renderer::render_live` and only in live playback (never in an export).

/// Fixed level of the click (`metronomeLevel`).
pub const METRONOME_LEVEL: f32 = 0.32;

/// The click at absolute `frame`: `frames_per_beat` per beat, `beats_per_bar` beats per bar.
pub fn metronome_sample(
    frame: i64,
    frames_per_beat: f64,
    beats_per_bar: i64,
    sample_rate: f64,
) -> f32 {
    if frames_per_beat.partial_cmp(&1.0) != Some(std::cmp::Ordering::Greater)
        || sample_rate.partial_cmp(&0.0) != Some(std::cmp::Ordering::Greater)
        || frame < 0
    {
        return 0.0;
    }
    let beat = (frame as f64 / frames_per_beat).floor() as i64;
    let beat_frame = (beat as f64 * frames_per_beat).round() as i64;
    let (mut age, mut b) = (frame - beat_frame, beat);
    if age < 0 {
        b -= 1;
        age = frame - (b as f64 * frames_per_beat).round() as i64;
    }
    click(
        age,
        beats_per_bar > 0 && b % beats_per_bar == 0,
        sample_rate,
    )
}

const CLICK_SECONDS: f64 = 0.035;

/// The click `age` frames after its beat.
fn click(age: i64, accent: bool, sample_rate: f64) -> f32 {
    if age < 0 || age as f64 >= CLICK_SECONDS * sample_rate {
        return 0.0;
    }
    let t = age as f64 / sample_rate;
    let freq = if accent { 1760.0 } else { 1320.0 };
    let env = (-t / 0.008).exp() * (age as f64 / (0.0005 * sample_rate + 1.0)).min(1.0);
    let gain = if accent { 1.0 } else { 0.7 };
    (gain * METRONOME_LEVEL as f64 * env * (std::f64::consts::TAU * freq * t).sin()) as f32
}

/// Mixes the clicks of a song with tempo changes into one block that starts at `position`. No allocation.
pub fn add_clicks(
    clock: &yamaar_model::tempo::Clock,
    position: i64,
    beats_per_bar: i64,
    sample_rate: f64,
    (l, r): (&mut [f32], &mut [f32]),
) {
    let end = position + l.len() as i64;
    // the last beat whose click may still sound
    let from = clock
        .beat(position as f64 / sample_rate - CLICK_SECONDS)
        .max(0.0);
    let mut b = from.floor() as i64;
    while clock.frames(b as f64, sample_rate) < end {
        let at = clock.frames(b as f64, sample_rate);
        let accent = beats_per_bar > 0 && b % beats_per_bar == 0;
        for (k, (l, r)) in l.iter_mut().zip(r.iter_mut()).enumerate() {
            let v = click(position + k as i64 - at, accent, sample_rate);
            *l += v;
            *r += v;
        }
        b += 1;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn with_tempo_changes_the_clicks_follow_and_with_one_tempo_they_are_the_same() {
        use yamaar_core::time::TempoPoint;
        use yamaar_model::tempo::Clock;
        let change = |beat, bpm| TempoPoint { beat, bpm };
        let run = |c: &Clock, block: usize| {
            let (mut l, mut r) = (vec![0.0f32; 192_000], vec![0.0f32; 192_000]);
            let both = l.chunks_mut(block).zip(r.chunks_mut(block));
            for (i, b) in both.enumerate() {
                add_clicks(c, (i * block) as i64, 4, FS, b);
            }
            assert_eq!(l, r);
            l
        };
        let same = run(&Clock::new(120.0, &[change(3.0, 120.0)]), 256);
        let plain: Vec<f32> = (0..192_000)
            .map(|f| metronome_sample(f, FPB, 4, FS))
            .collect();
        assert_eq!(same, plain);
        // 120 up to beat 2, then 60: beats at 0, 0.5, 1, 2, 3 s
        let c = Clock::new(120.0, &[change(2.0, 60.0)]);
        let v = run(&c, 256);
        assert_eq!(v, run(&c, 1000), "whatever the block size");
        let loud = |s: f64| {
            let at = (s * FS) as usize;
            v[at..at + 200].iter().any(|x| x.abs() > 0.05)
        };
        assert!([0.0, 0.5, 1.0, 2.0, 3.0].iter().all(|s| loud(*s)));
        assert!(![0.25, 1.5, 2.5, 3.5].iter().any(|s| loud(*s)));
    }

    const FS: f64 = 48000.0;
    const FPB: f64 = 24000.0; // 120 bpm

    fn peak(from: i64, n: i64, bar: i64) -> f32 {
        (from..from + n)
            .map(|f| metronome_sample(f, FPB, bar, FS).abs())
            .fold(0.0, f32::max)
    }

    #[test]
    fn a_click_sits_on_every_beat_and_nowhere_else() {
        assert!(peak(0, 1680, 4) > 0.1, "35 ms at the start of beat 0");
        assert!(peak(24000, 1680, 4) > 0.1, "beat 1");
        assert_eq!(peak(1700, 20000, 4), 0.0, "between the clicks");
    }

    #[test]
    fn the_first_beat_of_a_bar_is_louder_than_the_others() {
        assert!(peak(0, 1680, 4) > peak(24000, 1680, 4));
        assert!(
            peak(4 * 24000, 1680, 4) > peak(3 * 24000, 1680, 4),
            "beat 4 is the next bar's first"
        );
    }

    #[test]
    fn the_click_is_the_same_whatever_the_block_size() {
        let a: Vec<f32> = (0..3000).map(|f| metronome_sample(f, FPB, 4, FS)).collect();
        let b: Vec<f32> = (0..3000).map(|f| metronome_sample(f, FPB, 4, FS)).collect();
        assert_eq!(a, b);
        assert!(a.iter().all(|x| x.abs() <= METRONOME_LEVEL));
    }

    #[test]
    fn nonsense_input_is_silent() {
        assert_eq!(metronome_sample(-5, FPB, 4, FS), 0.0);
        assert_eq!(metronome_sample(10, 0.5, 4, FS), 0.0);
        assert_eq!(metronome_sample(10, FPB, 4, 0.0), 0.0);
        assert_eq!(metronome_sample(10, f64::NAN, 4, FS), 0.0);
    }
}
