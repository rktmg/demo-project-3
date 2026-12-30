//! An effect that takes over another's running state (`fork_begin`, `fork_step`, `fork_finish`), while the other goes on
//! processing, must from then on give exactly what the other gives for the same input: tails, envelopes, filter and
//! pitch-shifter state included.
use yamaar_dsp::{make_effect, params::default_params, Effect, ProcessContext};

const TAGS: [&str; 15] = [
    "eq",
    "compressor",
    "reverb",
    "delay",
    "tune",
    "limiter",
    "gate",
    "saturator",
    "crusher",
    "filter",
    "chorus",
    "flanger",
    "phaser",
    "tremolo",
    "utility",
];

fn input(k: usize, rate: f64) -> (f32, f32) {
    let t = k as f64 / rate * std::f64::consts::TAU;
    let mut x = (k as u32).wrapping_mul(2_654_435_761) ^ 0x5bd1_e995;
    x ^= x >> 15;
    let noise = (x.wrapping_mul(0x2c1b_3c6d) >> 8) as f32 / 16_777_216.0 - 0.5;
    let tone = (t * 220.0).sin() as f32 * 0.5;
    // bursts, so that envelopes and gates move
    let level = if (k / 3000).is_multiple_of(2) {
        1.0
    } else {
        0.1
    };
    ((tone + 0.2 * noise) * level, (tone - 0.2 * noise) * level)
}

fn run(fx: &mut dyn Effect, p: &[f32], from: usize, n: usize, rate: f64) -> Vec<(f32, f32)> {
    let ctx = ProcessContext::default();
    let (mut l, mut r): (Vec<f32>, Vec<f32>) = (from..from + n).map(|k| input(k, rate)).unzip();
    for (a, b) in l.chunks_mut(96).zip(r.chunks_mut(96)) {
        fx.process(a, b, p, &ctx, None);
    }
    l.into_iter().zip(r).collect()
}

#[test]
fn a_forked_effect_goes_on_exactly_like_the_one_it_was_forked_from() {
    for rate in [44100.0, 96000.0f64] {
        for tag in TAGS {
            let p = default_params(tag).unwrap_or_else(|| {
                let k = yamaar_fxparams::kit::find(tag).expect("parameters");
                k.params.iter().map(|q| q.default_normalised()).collect()
            });
            // before the fork: far enough for long echoes, or barely started
            for before in [300usize, 40_000] {
                for budget in [256usize, 5000, usize::MAX / 4] {
                    let mut a = make_effect(tag).unwrap();
                    let mut b = make_effect(tag).unwrap();
                    a.prepare(rate);
                    b.prepare(rate);
                    run(a.as_mut(), &p, 0, before, rate);
                    b.fork_begin(a.as_ref());
                    let mut at = before;
                    let mut steps = 0;
                    loop {
                        let mut left = budget;
                        let done = b.fork_step(a.as_ref(), &mut left);
                        run(a.as_mut(), &p, at, 64, rate);
                        at += 64;
                        if done {
                            break;
                        }
                        steps += 1;
                        assert!(steps < 100_000, "{tag}: never done");
                    }
                    b.fork_finish(a.as_ref());
                    let x = run(a.as_mut(), &p, at, 20_000, rate);
                    let y = run(b.as_mut(), &p, at, 20_000, rate);
                    let first = x.iter().zip(&y).position(|(x, y)| x != y);
                    assert_eq!(first, None, "{tag} {rate} {before} {budget}");
                }
            }
        }
    }
}
