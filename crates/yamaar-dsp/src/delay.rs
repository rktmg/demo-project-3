//! Stereo delay: up to 4 s, free (1 ms..2 s) or note-synced time, feedback up to 0.95 through a one-pole low-pass
//! ("tone"), linear-interpolated fractional read with a 60 ms glide on time changes.
use crate::common::{
    copy_ring, flush32, same_kind, smoothing_coeff, touch, Effect, ProcessContext, Smoother,
};
use crate::params::*;
use std::f64::consts::PI;

pub struct Delay {
    fs: f64,
    bufs: [Vec<f32>; 2],
    write_idx: usize,
    since_reset: usize,
    /// While taking over another delay's state: where its write position was at the start, and the frames of its past
    /// still to copy.
    forked_at: usize,
    fork_left: usize,
    current_delay: f64,
    time_smoothing: f64,
    smoothing: f64,
    lp: [f32; 2],
    delay_s: Smoother,
    fb_s: Smoother,
    wet_s: Smoother,
    dry_s: Smoother,
    tone_s: Smoother,
}

impl Delay {
    pub fn new() -> Self {
        let mut d = Delay {
            fs: 44100.0,
            bufs: [Vec::new(), Vec::new()],
            write_idx: 0,
            since_reset: 0,
            forked_at: 0,
            fork_left: 0,
            current_delay: 0.0,
            time_smoothing: 0.001,
            smoothing: 0.001,
            lp: [0.0; 2],
            delay_s: Smoother::default(),
            fb_s: Smoother::default(),
            wet_s: Smoother::default(),
            dry_s: Smoother::default(),
            tone_s: Smoother::default(),
        };
        d.prepare(44100.0);
        d
    }
}

impl Default for Delay {
    fn default() -> Self {
        Self::new()
    }
}

impl Effect for Delay {
    fn fork_begin(&mut self, from: &dyn Effect) {
        if let Some(o) = same_kind::<Delay>(from) {
            self.forked_at = o.write_idx;
            // only what has been written since its reset is ever read
            self.fork_left = o.since_reset.min(o.bufs[0].len());
        }
    }

    fn fork_step(&mut self, from: &dyn Effect, budget: &mut usize) -> bool {
        let Some(o) = same_kind::<Delay>(from) else {
            return true;
        };
        let len = o.bufs[0].len();
        let n = self.fork_left.min(*budget);
        // newest first: what lies `fork_left` frames before the start is the last to go
        let start = (self.forked_at + len - self.fork_left) % len;
        for (to, src) in self.bufs.iter_mut().zip(&o.bufs) {
            copy_ring(to, src, start, n);
        }
        self.fork_left -= n;
        *budget -= n;
        if self.fork_left > 0 {
            return false;
        }
        // then what has been written since, so that the last step has little to do
        let new = (o.write_idx + len - self.forked_at) % len;
        let n = new.min(*budget);
        for (to, src) in self.bufs.iter_mut().zip(&o.bufs) {
            copy_ring(to, src, self.forked_at, n);
        }
        self.forked_at = (self.forked_at + n) % len;
        *budget -= n;
        n == new
    }

    fn fork_finish(&mut self, from: &dyn Effect) {
        let Some(o) = same_kind::<Delay>(from) else {
            return;
        };
        let len = o.bufs[0].len();
        if self.bufs[0].len() != len {
            return;
        }
        let new = (o.write_idx + len - self.forked_at) % len;
        for (to, src) in self.bufs.iter_mut().zip(&o.bufs) {
            copy_ring(to, src, self.forked_at, new);
        }
        self.write_idx = o.write_idx;
        self.since_reset = o.since_reset;
        self.current_delay = o.current_delay;
        self.lp = o.lp;
        self.delay_s = o.delay_s;
        self.fb_s = o.fb_s;
        self.wet_s = o.wet_s;
        self.dry_s = o.dry_s;
        self.tone_s = o.tone_s;
    }

    fn prepare(&mut self, sample_rate: f64) {
        self.fs = sample_rate;
        let len = (DELAY_MAX_SECONDS * sample_rate).ceil() as usize + 8;
        for b in self.bufs.iter_mut() {
            *b = vec![0.0; len];
            touch(b);
        }
        self.time_smoothing = smoothing_coeff(0.06, sample_rate);
        self.smoothing = smoothing_coeff(0.02, sample_rate);
        self.reset();
    }

    fn reset(&mut self) {
        self.write_idx = 0;
        self.since_reset = 0;
        self.current_delay = 0.0;
        self.lp = [0.0; 2];
        for s in [
            &mut self.delay_s,
            &mut self.fb_s,
            &mut self.wet_s,
            &mut self.dry_s,
            &mut self.tone_s,
        ] {
            s.reset();
        }
    }

    fn process(
        &mut self,
        l: &mut [f32],
        r: &mut [f32],
        p: &[f32],
        ctx: &ProcessContext,
        _key: Option<(&[f32], &[f32])>,
    ) {
        let len = self.bufs[0].len();
        let target_delay = (delay_time_seconds(p, ctx.bpm) * self.fs).clamp(1.0, len as f64 - 4.0);
        let t_fb = delay_value(DELAY_FEEDBACK, p[DELAY_FEEDBACK]);
        let t_tone = delay_value(DELAY_TONE, p[DELAY_TONE]);
        let unit = |i: usize| -> f64 {
            let v = p[i];
            (if v.is_finite() { v } else { delay_default(i) }).clamp(0.0, 1.0) as f64
        };
        let (t_wet, t_dry) = (unit(DELAY_WET), unit(DELAY_DRY));
        for i in 0..l.len().min(r.len()) {
            let d = self.delay_s.step(target_delay, self.time_smoothing);
            self.current_delay = d;
            let fb = self.fb_s.step(t_fb, self.smoothing) as f32;
            let wet = self.wet_s.step(t_wet, self.smoothing) as f32;
            let dry = self.dry_s.step(t_dry, self.smoothing) as f32;
            let tone = self.tone_s.step(t_tone, self.smoothing);
            let c = (1.0 - (-2.0 * PI * tone / self.fs).exp()) as f32;

            let mut read_pos = self.write_idx as f64 - d;
            while read_pos < 0.0 {
                read_pos += len as f64;
            }
            let i0 = (read_pos as usize).min(len - 1);
            let frac = (read_pos - i0 as f64) as f32;
            let i1 = if i0 + 1 >= len { 0 } else { i0 + 1 };
            // until the line has been written for `d` frames after a reset it counts as silent
            let valid = self.since_reset as f64 >= d.ceil();
            let input = [l[i], r[i]];
            for ch in 0..2 {
                let b = &mut self.bufs[ch];
                let y = if valid {
                    b[i0] + (b[i1] - b[i0]) * frac
                } else {
                    0.0
                };
                self.lp[ch] = flush32(self.lp[ch] + (y - self.lp[ch]) * c);
                b[self.write_idx] = flush32(input[ch] + self.lp[ch] * fb);
                let out = input[ch] * dry + y * wet;
                if ch == 0 {
                    l[i] = out
                } else {
                    r[i] = out
                }
            }
            self.write_idx += 1;
            if self.write_idx >= len {
                self.write_idx = 0;
            }
            if self.since_reset < len {
                self.since_reset += 1;
            }
        }
    }

    fn tail_frames(&self) -> usize {
        self.current_delay as usize + 4
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn free_params(ms: f64, feedback: f64, wet: f32, dry: f32) -> Vec<f32> {
        let mut p = default_params("delay").unwrap();
        p[DELAY_SYNC] = 0.0;
        p[DELAY_TIME] = yamaar_core::units::log_unmap(ms, 1.0, 2000.0) as f32;
        p[DELAY_FEEDBACK] = yamaar_core::units::lin_unmap(feedback, 0.0, 0.95) as f32;
        p[DELAY_WET] = wet;
        p[DELAY_DRY] = dry;
        p[DELAY_TONE] = 1.0;
        p
    }

    fn run(p: &[f32], fs: f64, bpm: f64, n: usize) -> (Vec<f32>, Vec<f32>) {
        let mut d = Delay::new();
        d.prepare(fs);
        let mut l = vec![0.0; n];
        l[0] = 1.0;
        let mut r = vec![0.0; n];
        r[0] = 0.5;
        d.process(&mut l, &mut r, p, &ProcessContext { bpm }, None);
        (l, r)
    }

    #[test]
    fn first_echo_at_exact_time_and_level() {
        let p = free_params(10.0, 0.0, 0.5, 1.0);
        let (l, r) = run(&p, 48000.0, 120.0, 2000);
        assert_eq!(l[0], 1.0, "dry passes at once");
        assert!(
            (l[480] - 0.5).abs() < 1e-3,
            "echo of the left impulse at 480 frames: {}",
            l[480]
        );
        assert!((r[480] - 0.25).abs() < 1e-3, "independent right channel");
        assert!(l[1..480].iter().all(|x| x.abs() < 1e-6));
        assert!(
            l[481..].iter().all(|x| x.abs() < 1e-3),
            "no feedback → single echo"
        );
    }

    #[test]
    fn feedback_repeats_decay_geometrically() {
        let p = free_params(10.0, 0.5, 1.0, 0.0);
        let (l, _) = run(&p, 48000.0, 120.0, 3000);
        // tone at its maximum (20 kHz) leaves the repeats nearly unfiltered at 48 kHz
        let e1 = l[480];
        let e2 = l[960];
        let e3 = l[1440];
        assert!((e1 - 1.0).abs() < 1e-3);
        assert!((e2 / e1 - 0.5).abs() < 0.05, "ratio {}", e2 / e1);
        assert!((e3 / e2 - 0.5).abs() < 0.05);
    }

    #[test]
    fn tempo_sync_uses_the_note_division() {
        let mut p = default_params("delay").unwrap(); // sync on, division 1/8 D = 0.75 beat
        p[DELAY_WET] = 1.0;
        p[DELAY_DRY] = 0.0;
        let (l, _) = run(&p, 48000.0, 120.0, 48000);
        let echo = l.iter().position(|x| x.abs() > 0.5).unwrap();
        assert_eq!(echo, 18000, "0.75 beat at 120 bpm = 0.375 s = 18000 frames");
        let (l2, _) = run(&p, 48000.0, 60.0, 48000 * 2);
        assert_eq!(l2.iter().position(|x| x.abs() > 0.5).unwrap(), 36000);
    }

    #[test]
    fn max_feedback_stays_bounded() {
        let mut p = free_params(5.0, 0.95, 1.0, 0.0);
        p[DELAY_TONE] = 0.5;
        let (l, r) = run(&p, 44100.0, 120.0, 44100 * 5);
        assert!(l
            .iter()
            .chain(&r)
            .all(|x| x.is_finite() && x.abs() <= 1.0 + 1e-3));
        let early = l[..4000].iter().map(|x| x.abs()).fold(0.0f32, f32::max);
        let late = l[l.len() - 4000..]
            .iter()
            .map(|x| x.abs())
            .fold(0.0f32, f32::max);
        assert!(late < early);
    }

    #[test]
    fn longest_delay_fits_the_line() {
        let mut p = default_params("delay").unwrap();
        p[DELAY_SYNC] = 0.0;
        p[DELAY_TIME] = 1.0; // 2000 ms
        p[DELAY_DRY] = 0.0;
        p[DELAY_WET] = 1.0;
        let (l, _) = run(&p, 44100.0, 120.0, 100_000);
        assert_eq!(l.iter().position(|x| x.abs() > 0.5).unwrap(), 88200);
    }

    #[test]
    fn reset_silences_the_line() {
        let p = free_params(10.0, 0.9, 1.0, 1.0);
        let mut d = Delay::new();
        d.prepare(48000.0);
        let (mut l, mut r) = (vec![1.0; 1000], vec![1.0; 1000]);
        d.process(&mut l, &mut r, &p, &ProcessContext::default(), None);
        d.reset();
        let (mut l, mut r) = (vec![0.0; 3000], vec![0.0; 3000]);
        d.process(&mut l, &mut r, &p, &ProcessContext::default(), None);
        assert!(l.iter().chain(&r).all(|x| *x == 0.0));
    }

    #[test]
    fn block_size_invariance_bit_exact() {
        let p = free_params(7.3, 0.6, 0.4, 0.8);
        let src: Vec<f32> = (0..9000)
            .map(|i| ((i * 31 % 200) as f32 - 100.0) / 100.0)
            .collect();
        let mut whole = Delay::new();
        whole.prepare(44100.0);
        let (mut wl, mut wr) = (src.clone(), src.clone());
        whole.process(&mut wl, &mut wr, &p, &ProcessContext::default(), None);
        for bs in [1usize, 7, 64, 333, 1024] {
            let mut d = Delay::new();
            d.prepare(44100.0);
            let (mut l, mut r) = (src.clone(), src.clone());
            for (cl, cr) in l.chunks_mut(bs).zip(r.chunks_mut(bs)) {
                d.process(cl, cr, &p, &ProcessContext::default(), None);
            }
            assert_eq!(l, wl, "block size {bs}");
            assert_eq!(r, wr);
        }
    }
}
