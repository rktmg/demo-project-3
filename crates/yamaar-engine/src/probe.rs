//! How long a processor remembers what it was given, measured: the time after which a fresh instance that has heard only
//! the new input gives what one with another past gives. A second instance for a new order is ready once it has heard
//! that much of the real signal (see [`crate::Renderer::warm_need`]).
//!
//! Two instances with the same settings are used. One hears a loud burst first, the other does not; then both are given
//! the same quiet signal at the same song position. Where their outputs agree (within -60 dB of the output's peak) from
//! some point on, the past before that point no longer matters. A processor whose output also depends on something
//! the input does not set (a free-running oscillator, random numbers, a frozen buffer) never agrees, and is said to be so.
//! This is a measurement with one kind of signal, not a proof: a memory that only some other signal fills is not seen.

use std::collections::HashMap;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use yamaar_dsp::{Effect, ProcessContext};

/// The longest memory that is waited for, in seconds; also the longest a new order warms.
pub const LONGEST_SECONDS: f64 = 10.0;
/// The outputs have to agree this long to be believed: longer than the gap between the echoes of the built-in delay.
const AGREE_SECONDS: f64 = 4.5;
const BLOCK: usize = 256;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Memory {
    /// The past matters for this many frames.
    Frames(u64),
    /// Still dying away after [`LONGEST_SECONDS`].
    Longer,
    /// Two instances do not come to agree: their state cannot be rebuilt from the input.
    Unreproducible,
}

const FORGOTTEN: u64 = u64::MAX - 2;

/// Where a measurement is put when it is done; read by the audio thread.
#[derive(Debug, Default)]
pub struct MemoryCell(AtomicU64);

impl MemoryCell {
    pub fn set(&self, m: Memory) {
        let v = match m {
            Memory::Frames(n) => n.min(u64::MAX - 8) + 1,
            Memory::Longer => u64::MAX,
            Memory::Unreproducible => u64::MAX - 1,
        };
        // (one that was forgotten stays so: a measurement still running was made with settings that no longer hold)
        let mut was = self.0.load(Ordering::Acquire);
        while was != FORGOTTEN {
            match self
                .0
                .compare_exchange(was, v, Ordering::AcqRel, Ordering::Acquire)
            {
                Ok(_) => break,
                Err(now) => was = now,
            }
        }
    }

    /// The settings changed: nothing measured holds any more, and the fixed time applies.
    pub fn forget(&self) {
        self.0.store(FORGOTTEN, Ordering::Release);
    }

    /// `None` until measured.
    pub fn get(&self) -> Option<Memory> {
        match self.0.load(Ordering::Acquire) {
            0 | FORGOTTEN => None,
            u64::MAX => Some(Memory::Longer),
            v if v == u64::MAX - 1 => Some(Memory::Unreproducible),
            v => Some(Memory::Frames(v - 1)),
        }
    }
}

/// White noise in -1..1, the same for the same `k`.
fn noise(k: usize) -> f64 {
    let mut x = (k as u32).wrapping_mul(2_654_435_761) ^ 0x5bd1_e995;
    x ^= x >> 15;
    x = x.wrapping_mul(0x2c1b_3c6d);
    x ^= x >> 13;
    f64::from(x >> 8) / 8_388_608.0 - 1.0
}

/// Measures at `rate`. `None` when `stop` said so before there was an answer. Each closure processes one block in place, at the song position given; `with_past` is called for
/// the burst first. Control thread or a thread of its own.
pub fn measure(
    rate: f64,
    mut fresh: impl FnMut(&mut [f32], &mut [f32], i64),
    mut with_past: impl FnMut(&mut [f32], &mut [f32], i64),
    stop: impl Fn() -> bool,
) -> Option<Memory> {
    let second = rate as usize;
    // (not a whole number of blocks or of any usual modulation period)
    let burst = second + second * 3 / 10 + 41;
    let tone = |f: f64, k: usize| (std::f64::consts::TAU * f * k as f64 / rate).sin();
    let mut b = [[0.0f32; BLOCK]; 2];
    let mut a = [[0.0f32; BLOCK]; 2];
    let mut at = 0usize;
    while at < burst {
        if stop() {
            return None;
        }
        let n = BLOCK.min(burst - at);
        for k in 0..n {
            let x = (0.6 * noise(at + k + 7919) + 0.35 * tone(97.0, at + k)) as f32;
            (b[0][k], b[1][k]) = (x, x);
        }
        let [l, r] = &mut b;
        with_past(&mut l[..n], &mut r[..n], at as i64);
        at += n;
    }
    let agree = (AGREE_SECONDS * rate) as usize;
    let limit = (LONGEST_SECONDS * rate) as usize + agree;
    let (mut k, mut differ_until, mut peak) = (0usize, 0usize, 1e-3f32);
    // the largest difference in the second second, in one half way, and in the latest: a memory that is only long goes on
    // shrinking
    let (mut early, mut middle, mut late) = (0.0f32, 0.0f32, 0.0f32);
    while k < limit {
        if stop() {
            return None;
        }
        for j in 0..BLOCK {
            let x = (0.03 * noise(k + j) + 0.03 * tone(220.0, k + j)) as f32;
            (a[0][j], a[1][j]) = (x, x);
        }
        b = a;
        let position = (burst + k) as i64;
        let [l, r] = &mut a;
        fresh(l, r, position);
        let [l, r] = &mut b;
        with_past(l, r, position);
        let mut apart = 0.0f32;
        for (x, y) in a.iter().flatten().zip(b.iter().flatten()) {
            if !x.is_finite() || !y.is_finite() {
                return Some(Memory::Unreproducible);
            }
            peak = peak.max(x.abs());
            apart = apart.max((x - y).abs());
        }
        if (second..2 * second).contains(&k) {
            early = early.max(apart);
        }
        if (limit / 2..limit / 2 + second).contains(&k) {
            middle = middle.max(apart);
        }
        if k / second != (k + BLOCK) / second {
            late = 0.0;
        }
        late = late.max(apart);
        k += BLOCK;
        if apart > 1e-3 * peak {
            differ_until = k;
        } else if k >= differ_until + agree {
            return Some(match differ_until as f64 <= LONGEST_SECONDS * rate {
                true => Memory::Frames(differ_until as u64),
                false => Memory::Longer,
            });
        }
    }
    Some(match late < 0.7 * early && late < 0.85 * middle {
        true => Memory::Longer,
        false => Memory::Unreproducible,
    })
}

/// One built-in effect to be measured: two fresh ones prepared like it.
pub struct Job {
    pub(crate) cell: Arc<MemoryCell>,
    pub(crate) pair: [Box<dyn Effect>; 2],
    pub(crate) params: Vec<f32>,
    /// What the answer is kept under.
    pub(crate) name: (String, Vec<u32>),
    pub(crate) rate: f64,
    pub(crate) bpm: f64,
}

impl Job {
    pub(crate) fn new(
        cell: Arc<MemoryCell>,
        pair: [Box<dyn Effect>; 2],
        name: (&str, Vec<f32>),
        rate: f64,
        bpm: f64,
    ) -> Job {
        let params = name.1;
        Job {
            cell,
            pair,
            name: (
                name.0.to_owned(),
                params.iter().map(|v| v.to_bits()).collect(),
            ),
            params,
            rate,
            bpm,
        }
    }
}

type Name = (String, Vec<u32>, u64, u64);

fn known() -> &'static Mutex<HashMap<Name, Memory>> {
    static KNOWN: OnceLock<Mutex<HashMap<Name, Memory>>> = OnceLock::new();
    KNOWN.get_or_init(Default::default)
}

/// Kept answers at most; settings are turned through many values in a long session.
const MOST_KNOWN: usize = 512;

/// Measures on a thread of its own and puts each answer in its cell. Answers already known are put there at once.
pub fn run(jobs: Vec<Job>) {
    let mut left = Vec::new();
    {
        let known = known().lock().unwrap_or_else(|e| e.into_inner());
        for j in jobs {
            let name = (
                j.name.0.clone(),
                j.name.1.clone(),
                j.rate.to_bits(),
                j.bpm.to_bits(),
            );
            match known.get(&name) {
                Some(&m) => j.cell.set(m),
                None => left.push((name, j)),
            }
        }
    }
    if left.is_empty() {
        return;
    }
    // (no thread: nothing is measured, and the fixed warm-up is what applies)
    let _ = std::thread::Builder::new()
        .name("yamaar-probe".into())
        .spawn(move || {
            for (name, job) in left {
                let found = known()
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .get(&name)
                    .copied();
                let m = found
                    .unwrap_or_else(|| measure_builtin(job.pair, &job.params, job.rate, job.bpm));
                job.cell.set(m);
                let mut known = known().lock().unwrap_or_else(|e| e.into_inner());
                if known.len() >= MOST_KNOWN {
                    known.clear();
                }
                known.insert(name, m);
            }
        });
}

/// [`measure`] of a built-in effect.
pub fn measure_builtin(pair: [Box<dyn Effect>; 2], params: &[f32], rate: f64, bpm: f64) -> Memory {
    let [mut a, mut b] = pair;
    let ctx = ProcessContext { bpm };
    measure(
        rate,
        |l, r, _| a.process(l, r, params, &ctx, None),
        |l, r, _| b.process(l, r, params, &ctx, None),
        || false,
    )
    .unwrap_or(Memory::Unreproducible)
}

#[cfg(test)]
mod tests {
    use super::*;

    const RATE: f64 = 48_000.0;

    fn builtin(tag: &str, set: &[(usize, f32)]) -> Memory {
        let kind = yamaar_model::EffectKind::from_tag(tag);
        let effect = yamaar_model::Effect::new(1, kind, Vec::new());
        let mut params = crate::offline::effect_params(&effect).unwrap_or_default();
        for &(i, v) in set {
            params[i] = v;
        }
        let pair = [(); 2].map(|_| {
            let mut f = yamaar_dsp::make_effect(tag).expect("a built-in effect");
            f.prepare(RATE);
            f
        });
        measure_builtin(pair, &params, RATE, 120.0)
    }

    /// A one-pole smoother: forgets at a rate its coefficient sets.
    fn leaky(keep: f64) -> impl FnMut(&mut [f32], &mut [f32], i64) {
        let mut y = 0.0f64;
        move |l, r, _| {
            for (a, b) in l.iter_mut().zip(r) {
                y = keep * y + (1.0 - keep) * f64::from(*a);
                *a = y as f32;
                *b = y as f32;
            }
        }
    }

    fn of(keep: f64) -> Memory {
        measure(RATE, leaky(keep), leaky(keep), || false).expect("not stopped")
    }

    #[test]
    fn what_holds_nothing_is_ready_at_once() {
        assert_eq!(of(0.0), Memory::Frames(0));
    }

    #[test]
    fn a_longer_memory_is_measured_longer() {
        let (Memory::Frames(short), Memory::Frames(long)) = (of(0.999), of(0.9999)) else {
            panic!("both die away within seconds");
        };
        // 1000 against 10000 samples of time constant
        assert!(short > 1_000 && short < 20_000, "{short}");
        assert!(long > 5 * short && long < 200_000, "{long}");
    }

    #[test]
    fn what_dies_too_slowly_is_said_to_be_longer() {
        assert_eq!(of(0.999_999), Memory::Longer);
    }

    #[test]
    fn what_the_input_does_not_set_is_said_to_be_so() {
        // an oscillator that runs from the start of the instance: the one with a past is elsewhere in its cycle
        let free = || {
            let mut k = 0u64;
            move |l: &mut [f32], r: &mut [f32], _: i64| {
                for (a, b) in l.iter_mut().zip(r) {
                    let g = (k as f64 * 0.0007).sin() as f32;
                    (*a, *b) = (*a * g, *b * g);
                    k += 1;
                }
            }
        };
        assert_eq!(
            measure(RATE, free(), free(), || false),
            Some(Memory::Unreproducible)
        );
    }

    #[test]
    fn a_stopped_measurement_has_no_answer() {
        assert_eq!(measure(RATE, leaky(0.5), leaky(0.5), || true), None);
    }

    #[test]
    fn a_cell_gives_back_what_was_put_in() {
        let c = MemoryCell::default();
        assert_eq!(c.get(), None);
        for m in [
            Memory::Frames(0),
            Memory::Frames(12_345),
            Memory::Longer,
            Memory::Unreproducible,
        ] {
            c.set(m);
            assert_eq!(c.get(), Some(m));
        }
        c.forget();
        assert_eq!(c.get(), None);
        c.set(Memory::Frames(1));
        assert_eq!(c.get(), None, "a late answer is not taken");
    }

    #[test]
    fn the_built_in_effects_are_measured_by_what_they_hold() {
        for tag in ["eq", "compressor", "delay", "reverb", "tune"] {
            println!("{tag}: {:?}", builtin(tag, &[]));
        }
        // the pitch corrector's grains stand where its whole past put them
        assert_eq!(builtin("tune", &[]), Memory::Unreproducible);
        let Memory::Frames(eq) = builtin("eq", &[]) else {
            panic!("an equaliser forgets");
        };
        assert!(eq < 48_000, "{eq}");
        // a reverb holds what it was given far longer than an equaliser
        match builtin("reverb", &[]) {
            Memory::Frames(n) => assert!(n > eq + 24_000, "{n} against {eq}"),
            Memory::Longer => {}
            Memory::Unreproducible => panic!("the reverb follows from its input"),
        }
    }
}
