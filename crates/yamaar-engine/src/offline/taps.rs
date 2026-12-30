//! Meter / spectrum taps read by the UI and the per-track send taps.

use super::*;

impl<'a> Renderer<'a> {
    /// Hands every strip's post-fader peak (track id, left, right) accumulated since the previous call to `f` and
    /// clears it. No allocation: this runs on the audio thread.
    pub fn drain_peaks(&mut self, mut f: impl FnMut(i64, f32, f32)) {
        for s in self.strips.iter_mut() {
            f(s.id, s.peak.0, s.peak.1);
            s.peak = (0.0, 0.0);
        }
    }

    /// Hands every effect's meter values (track id, GUI insert index, input peak, output peak, gain reduction dB)
    /// accumulated since the previous call to `f` and clears them. No allocation: this runs on the audio thread.
    pub fn drain_fx_peaks(&mut self, mut f: impl FnMut(i64, usize, f32, f32, f32)) {
        for s in self.strips.iter_mut() {
            for slot in s.fx.iter_mut().filter(|x| x.ui_index != usize::MAX) {
                f(
                    s.id,
                    slot.ui_index,
                    slot.peak_in,
                    slot.peak_out,
                    slot.gain_reduction,
                );
                (slot.peak_in, slot.peak_out, slot.gain_reduction) = (0.0, 0.0, 0.0);
            }
        }
    }

    /// Hands the spectrum of every effect that has one (track id, GUI insert index, bands 0..1) to `f`. No allocation: this
    /// runs on the audio thread.
    pub fn drain_fx_spectra(&self, mut f: impl FnMut(i64, usize, &[f32])) {
        for s in &self.strips {
            for slot in s.fx.iter().filter(|x| x.ui_index != usize::MAX) {
                if let Proc::Builtin(fx) = &slot.proc {
                    if let Some(b) = fx.spectrum() {
                        f(s.id, slot.ui_index, b);
                    }
                }
            }
        }
    }

    pub(super) fn tap_sends(&mut self, i: usize, m: usize, pre: bool, position: i64) {
        for k in 0..self.strips[i].sends.len() {
            let (target, level, is_pre, has_curve) = {
                let sp = &self.strips[i].sends[k];
                (sp.target, sp.level, sp.pre, sp.curve.is_some())
            };
            if is_pre != pre {
                continue;
            }
            if level == 0.0 && !has_curve {
                let sp = &mut self.strips[i].sends[k];
                if sp.ramp_from.is_none() {
                    sp.last = 0.0;
                    continue;
                }
            }
            if has_curve {
                let sp = &self.strips[i].sends[k];
                // automated level: factor × clamp(curve, 0..2), per frame (pan neutral)
                strip_targets(
                    sp.curve.as_ref(),
                    None,
                    sp.factor,
                    0.0,
                    0.0,
                    position,
                    m,
                    &mut self.gl[..m],
                    &mut self.gr[..m],
                );
            }
            let (src, dst) = if i < target {
                let (x, y) = self.strips.split_at_mut(target);
                (&mut x[i], &mut y[0])
            } else {
                let (x, y) = self.strips.split_at_mut(i);
                (&mut y[0], &mut x[target])
            };
            if !has_curve {
                self.gl[..m].fill(level);
            }
            if let Some(a) = src.sends[k].ramp_from.take() {
                ramp_into(&mut self.gl[..m], a);
            }
            src.sends[k].last = self.gl[m.saturating_sub(1)];
            for n in 0..m {
                let (gl, gr) = (self.gl[n], self.gl[n]);
                src.tl[n] = src.l[n] * gl;
                src.tr[n] = src.r[n] * gr;
            }
            if let Some(dl) = src.sends[k].delay.as_mut() {
                dl.process(&mut src.tl[..m], &mut src.tr[..m]);
            }
            for n in 0..m {
                dst.l[n] += src.tl[n];
                dst.r[n] += src.tr[n];
            }
        }
    }
}
