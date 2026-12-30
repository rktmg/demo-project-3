use std::any::Any;

/// Information a processor may need besides audio and parameters.
#[derive(Clone, Copy, Debug)]
pub struct ProcessContext {
    /// Project tempo in beats per minute (used by the delay's note-synced mode).
    pub bpm: f64,
}

impl Default for ProcessContext {
    fn default() -> Self {
        ProcessContext { bpm: 120.0 }
    }
}

/// A stereo in-place effect.
pub trait Effect: Send + Any {
    /// Begins to take over the running state of `from`, an effect of the same kind prepared for the same rate, while
    /// `from` goes on processing. Follow with [`fork_step`](Self::fork_step) until it says it is done, then
    /// [`fork_finish`](Self::fork_finish). None of the three allocates.
    fn fork_begin(&mut self, _from: &dyn Effect) {}
    /// Copies part of the large buffers, at most `budget` frames (and takes what it copied off `budget`). True when
    /// nothing large is left and the copy is nearly up to date with `from`. It gets there only when `budget` is several
    /// times what `from` processes between two calls.
    fn fork_step(&mut self, _from: &dyn Effect, _budget: &mut usize) -> bool {
        true
    }
    /// Copies what is small and what `from` has changed since [`fork_begin`](Self::fork_begin). From here on this effect
    /// gives, for the same input, what `from` gives.
    fn fork_finish(&mut self, from: &dyn Effect);
    /// Allocate everything for `sample_rate`. Not real-time safe.
    fn prepare(&mut self, sample_rate: f64);
    /// Clear all state (no allocation).
    fn reset(&mut self);
    /// Process `l.len() == r.len()` frames in place. `params` are the normalised parameters of the effect.
    /// `key` is an optional external detector signal (sidechain) for effects that support it.
    fn process(
        &mut self,
        l: &mut [f32],
        r: &mut [f32],
        params: &[f32],
        ctx: &ProcessContext,
        key: Option<(&[f32], &[f32])>,
    );
    /// Number of frames the effect keeps ringing after its input stops (for tail rendering).
    fn tail_frames(&self) -> usize;
    /// Frames of latency the effect adds (all effects here are zero-latency).
    fn latency_frames(&self) -> usize {
        0
    }
    /// Effects that keep their latency while bypassed (YamAar Tune) are told here instead of being left out.
    fn handles_bypass_itself(&self) -> bool {
        false
    }
    fn set_bypassed(&mut self, _bypassed: bool) {}
    /// Largest gain reduction in dB since the previous call, then cleared (meter hook; 0 for effects without one).
    fn take_gain_reduction_db(&mut self) -> f32 {
        0.0
    }
    /// The latest spectrum of the effect's output (see [`crate::spectrum`]); `None` for effects that show none.
    fn spectrum(&self) -> Option<&[f32]> {
        None
    }
}

/// One-pole smoother toward a target. The first value jumps straight to the target.
#[derive(Clone, Copy, Debug, Default)]
pub struct Smoother {
    value: f64,
    ready: bool,
}

impl Smoother {
    pub fn step(&mut self, target: f64, coeff: f64) -> f64 {
        if !self.ready {
            self.value = target;
            self.ready = true;
            return self.value;
        }
        self.value += (target - self.value) * coeff;
        if (target - self.value).abs() < 1.0e-9 {
            self.value = target;
        }
        self.value
    }
    pub fn reset(&mut self) {
        self.ready = false;
    }
}

/// `1 - exp(-1 / (seconds * sample_rate))`: coefficient of a one-pole smoother with the given time constant.
pub fn smoothing_coeff(seconds: f64, sample_rate: f64) -> f64 {
    1.0 - (-1.0 / (seconds * sample_rate)).exp()
}

/// Flush tiny values to zero so recursive filters never reach the denormal range.
#[inline]
pub fn flush32(x: f32) -> f32 {
    if x.abs() < 1.0e-20 {
        0.0
    } else {
        x
    }
}
#[inline]
pub fn flush64(x: f64) -> f64 {
    if x.abs() < 1.0e-30 {
        0.0
    } else {
        x
    }
}

/// `other` as the same type as the caller, when it is.
pub fn same_kind<T: Any>(other: &dyn Effect) -> Option<&T> {
    (other as &dyn Any).downcast_ref::<T>()
}

/// Copies `count` elements of the ring `from`, beginning at `start`, to the same places of `to` (a ring of the same length).
pub fn copy_ring<T: Copy>(to: &mut [T], from: &[T], start: usize, count: usize) {
    let n = from.len();
    if n == 0 || to.len() != n {
        return;
    }
    let count = count.min(n);
    let start = start % n;
    let first = count.min(n - start);
    to[start..start + first].copy_from_slice(&from[start..start + first]);
    to[..count - first].copy_from_slice(&from[..count - first]);
}

/// Writes to every page of a freshly made buffer, so that the first use in the audio callback does not have to wait for
/// the operating system to provide the memory.
pub fn touch<T: Copy + Default>(buf: &mut [T]) {
    let step = (4096 / std::mem::size_of::<T>().max(1)).max(1);
    for v in buf.iter_mut().step_by(step) {
        *v = std::hint::black_box(T::default());
    }
}
