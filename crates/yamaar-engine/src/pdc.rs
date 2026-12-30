//! Graph-aware plug-in delay compensation (CP09d).
//!
//! Every strip has `own` frames of latency from its insert effects. Its signal then travels to the folder/master (the
//! main route) and into every active send target. `lout(i) = own(i) + max over its routes of lout(target)`; that is how
//! much earlier the strip's sources must start so that everything arrives at the master aligned. A route that is
//! shorter than the longest route out of the same strip is delayed by the difference (`edge_delay`).
//!
//! The plan is plugin-agnostic and computed once when a renderer is built. Cycles (which the mixer routing cannot
//! produce, because folder cycles are broken first) are still handled explicitly: a back edge counts as 0 and is
//! reported.

use crate::hosted::MAX_PDC_FRAMES;

/// A fixed-length stereo delay line (allocated when the renderer is built, never while rendering).
pub struct DelayLine {
    l: Vec<f32>,
    r: Vec<f32>,
    pos: usize,
}

impl DelayLine {
    pub fn new(frames: usize) -> DelayLine {
        DelayLine {
            l: vec![0.0; frames.max(1)],
            r: vec![0.0; frames.max(1)],
            pos: 0,
        }
    }
    pub fn delay(&self) -> usize {
        self.l.len()
    }
    pub fn clear(&mut self) {
        self.l.fill(0.0);
        self.r.fill(0.0);
        self.pos = 0;
    }
    /// Takes over what is on its way in `other`. When both delay by the same, the two lines change their memory, and
    /// `other` is given back the next `keep` frames it has to give out (it may still be played while it fades out): the
    /// work is bounded by `keep`, however long the delay is. When the delay changed (a plug-in with latency came or
    /// went), the newest frames `other` holds are copied, each as old as it is there; `other` is left as it is. No
    /// allocation.
    pub fn take_over(&mut self, other: &mut DelayLine, keep: usize) {
        let n = self.l.len();
        if n != other.l.len() {
            self.copy_newest(other);
            return;
        }
        std::mem::swap(&mut self.l, &mut other.l);
        std::mem::swap(&mut self.r, &mut other.r);
        self.pos = other.pos;
        let keep = keep.min(n);
        let first = keep.min(n - self.pos);
        for range in [self.pos..self.pos + first, 0..keep - first] {
            other.l[range.clone()].copy_from_slice(&self.l[range.clone()]);
            other.r[range.clone()].copy_from_slice(&self.r[range]);
        }
    }
    fn copy_newest(&mut self, other: &DelayLine) {
        let (n, m) = (self.l.len(), other.l.len());
        let count = n.min(m);
        // `other.pos` is its oldest frame; the newest `count` go to the end of this line, which starts at its oldest
        let from = (other.pos + m - count) % m;
        let first = count.min(m - from);
        for (to, src) in [(&mut self.l, &other.l), (&mut self.r, &other.r)] {
            to[..n - count].fill(0.0);
            to[n - count..n - count + first].copy_from_slice(&src[from..from + first]);
            to[n - count + first..].copy_from_slice(&src[..count - first]);
        }
        self.pos = 0;
    }
    /// Delays the block in place by `delay()` frames. No allocation.
    pub fn process(&mut self, l: &mut [f32], r: &mut [f32]) {
        let n = self.l.len();
        for k in 0..l.len().min(r.len()) {
            let (ol, or) = (self.l[self.pos], self.r[self.pos]);
            self.l[self.pos] = l[k];
            self.r[self.pos] = r[k];
            l[k] = ol;
            r[k] = or;
            self.pos += 1;
            if self.pos == n {
                self.pos = 0;
            }
        }
    }
}

/// Result of [`plan`].
pub struct PdcPlan {
    /// Frames each strip's sources start earlier (own latency + the longest route onward).
    pub lout: Vec<i64>,
    /// Delay on the main route out of each strip (0 = none).
    pub main_delay: Vec<i64>,
    /// Delay on each send route, parallel to the `sends` input.
    pub send_delay: Vec<Vec<i64>>,
    pub warnings: Vec<String>,
}

/// `own[i]` = latency of strip i's inserts; `main[i]` = its main destination; `sends[i]` = active send targets.
/// `ids` are only used in warnings.
pub fn plan(own: &[i64], main: &[Option<usize>], sends: &[Vec<usize>], ids: &[i64]) -> PdcPlan {
    let n = own.len();
    let mut warnings = Vec::new();
    let mut own: Vec<i64> = own.to_vec();
    for (i, o) in own.iter_mut().enumerate() {
        if *o > MAX_PDC_FRAMES {
            warnings.push(format!(
                "track {}: plug-in latency of {} frames exceeds the compensation limit of {}; compensation is clamped",
                ids[i], *o, MAX_PDC_FRAMES
            ));
            *o = MAX_PDC_FRAMES;
        }
    }
    // memoised depth-first search; state 0 = new, 1 = on the stack, 2 = done
    let mut state = vec![0u8; n];
    let mut lout = vec![0i64; n];
    fn visit(
        i: usize,
        own: &[i64],
        main: &[Option<usize>],
        sends: &[Vec<usize>],
        ids: &[i64],
        state: &mut [u8],
        lout: &mut [i64],
        warnings: &mut Vec<String>,
    ) -> i64 {
        match state[i] {
            2 => return lout[i],
            1 => {
                warnings.push(format!(
                    "track {}: routing cycle found while computing delay compensation; that route counts as 0",
                    ids[i]
                ));
                return 0;
            }
            _ => {}
        }
        state[i] = 1;
        let mut best = 0i64;
        let targets = main[i].into_iter().chain(sends[i].iter().copied());
        for t in targets {
            if t != i {
                best = best.max(visit(t, own, main, sends, ids, state, lout, warnings));
            } else {
                warnings.push(format!(
                    "track {}: routes to itself; delay compensation ignores that route",
                    ids[i]
                ));
            }
        }
        let total = (own[i] + best).min(MAX_PDC_FRAMES);
        if own[i] + best > MAX_PDC_FRAMES {
            warnings.push(format!(
                "track {}: total path latency {} frames exceeds the compensation limit of {}; compensation is clamped",
                ids[i],
                own[i] + best,
                MAX_PDC_FRAMES
            ));
        }
        state[i] = 2;
        lout[i] = total;
        total
    }
    for i in 0..n {
        visit(
            i,
            &own,
            main,
            sends,
            ids,
            &mut state,
            &mut lout,
            &mut warnings,
        );
    }
    let mut main_delay = vec![0i64; n];
    let mut send_delay: Vec<Vec<i64>> = sends.iter().map(|s| vec![0; s.len()]).collect();
    for i in 0..n {
        let routes = main[i]
            .into_iter()
            .filter(|t| *t != i)
            .chain(sends[i].iter().copied().filter(|t| *t != i));
        let longest = routes.map(|t| lout[t]).max().unwrap_or(0);
        if let Some(t) = main[i].filter(|t| *t != i) {
            main_delay[i] = (longest - lout[t]).max(0);
        }
        for (k, t) in sends[i].iter().enumerate() {
            if *t != i {
                send_delay[i][k] = (longest - lout[*t]).max(0);
            }
        }
    }
    PdcPlan {
        lout,
        main_delay,
        send_delay,
        warnings,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_changed_delay_keeps_what_is_on_its_way() {
        for (was, now) in [(100, 160), (160, 100), (64, 64), (1, 5), (5, 1)] {
            let mut old = DelayLine::new(was);
            // the frames 1..=1000 have gone in
            let mut x: Vec<f32> = (1..=1000).map(|k| k as f32).collect();
            let mut y = x.clone();
            old.process(&mut x, &mut y);
            let mut new = DelayLine::new(now);
            new.take_over(&mut old, 0);
            let mut l = vec![0.0; now];
            let mut r = vec![0.0; now];
            new.process(&mut l, &mut r);
            assert_eq!(l, r);
            // what comes out next is what went in `now` frames before, where the old line still had it
            for (k, v) in l.iter().enumerate() {
                let went_in = 1001 + k as i64 - now as i64;
                let held = went_in > 1000 - was as i64;
                let want = if held { went_in as f32 } else { 0.0 };
                assert_eq!(*v, want, "{was} to {now}, frame {k}");
            }
        }
    }

    #[test]
    fn serial_chain_to_master_shifts_by_own() {
        // strip 0 (latency 100) -> master 1
        let p = plan(&[100, 0], &[Some(1), None], &[vec![], vec![]], &[1, 2]);
        assert_eq!(p.lout, vec![100, 0]);
        assert_eq!(p.main_delay, vec![0, 0]);
    }

    #[test]
    fn master_latency_shifts_everything() {
        let p = plan(
            &[0, 0, 50],
            &[Some(2), Some(2), None],
            &[vec![], vec![], vec![]],
            &[1, 2, 3],
        );
        assert_eq!(p.lout, vec![50, 50, 50]);
    }

    #[test]
    fn send_to_slow_return_delays_the_dry_path() {
        // strip 0 -> master 2 (main) and send -> return 1 (latency 200) -> master 2
        let p = plan(
            &[0, 200, 0],
            &[Some(2), Some(2), None],
            &[vec![1], vec![], vec![]],
            &[1, 2, 3],
        );
        assert_eq!(p.lout, vec![200, 200, 0]);
        assert_eq!(
            p.main_delay[0], 200,
            "dry route must wait for the slow return"
        );
        assert_eq!(p.send_delay[0], vec![0]);
    }

    #[test]
    fn folder_with_latency_aligns_siblings() {
        // 0 (lat 30) and 1 (lat 0) -> folder 2 (lat 100) -> master 3
        let p = plan(
            &[30, 0, 100, 0],
            &[Some(2), Some(2), Some(3), None],
            &[vec![], vec![], vec![], vec![]],
            &[1, 2, 3, 4],
        );
        assert_eq!(p.lout, vec![130, 100, 100, 0]);
        assert_eq!(p.main_delay, vec![0, 0, 0, 0]);
    }

    #[test]
    fn cycle_is_reported_not_followed() {
        let p = plan(&[0, 0], &[Some(1), Some(0)], &[vec![], vec![]], &[1, 2]);
        assert!(p.warnings.iter().any(|w| w.contains("cycle")));
    }

    #[test]
    fn limit_is_enforced_with_a_warning() {
        let p = plan(
            &[MAX_PDC_FRAMES + 5, 0],
            &[Some(1), None],
            &[vec![], vec![]],
            &[1, 2],
        );
        assert_eq!(p.lout[0], MAX_PDC_FRAMES);
        assert!(!p.warnings.is_empty());
    }

    #[test]
    fn delay_line_delays_by_its_length() {
        let mut d = DelayLine::new(3);
        let (mut l, mut r) = ([1.0, 2.0, 3.0, 4.0, 5.0], [0.0; 5]);
        d.process(&mut l, &mut r);
        assert_eq!(l, [0.0, 0.0, 0.0, 1.0, 2.0]);
    }
}
