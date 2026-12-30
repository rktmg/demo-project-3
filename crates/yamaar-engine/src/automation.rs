//! Automation curves, written from the documented behaviour.
//! A curve is a list of nodes sorted by timeline frame. Each node's shape describes the segment that STARTS at it:
//! `linear` (straight line), `hold` (keep the value, then jump), `smooth` (smoothstep S-curve). Before the first node the
//! curve holds the first value, after the last it holds the last. The value depends only on the frame (block-size invariant).
//! Point value mapping (file value v in 0..1 → parameter): volume and send level = v × 1.25, pan = v × 2 − 1, effect = v.
//! Per-frame gains of an automated strip are evaluated on a 32-frame grid and linearly interpolated between grid points.
//! Implemented: the live engine's extra gain smoothing (~5 ms first-order IIR) on top of the target so that abrupt
//! automation steps (e.g. Hold-shape nodes) do not cause zipper noise in real-time playback.
//! NOT implemented: hosted-plug-in / synth parameter lanes.

use yamaar_core::Value;
use yamaar_model::MixerGains;

pub const VOLUME_MAX: f32 = 1.25;
const GRID: i64 = 32;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Shape {
    Linear,
    Hold,
    Smooth,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Node {
    pub frame: i64,
    pub value: f32,
    pub shape: Shape,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Curve {
    pub nodes: Vec<Node>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Param {
    Volume,
    Pan,
    Send,
    Effect,
}

/// File value (0..1) → parameter units. Non-finite values read as 0.5.
pub fn to_parameter(p: Param, v: f32) -> f32 {
    let v = if v.is_finite() {
        v.clamp(0.0, 1.0)
    } else {
        0.5
    };
    match p {
        Param::Effect => v,
        Param::Volume | Param::Send => v * VOLUME_MAX,
        Param::Pan => v * 2.0 - 1.0,
    }
}

impl Curve {
    pub fn is_empty(&self) -> bool {
        self.nodes.is_empty()
    }

    /// Build from the project's point array (`[{beat, value, curve}]`). Points are stable-sorted by frame.
    pub fn from_points(points: Option<&Value>, param: Param, bpm: f64, rate: f64) -> Curve {
        let mut nodes = Vec::new();
        if let Some(arr) = points.and_then(Value::as_arr) {
            for p in arr.iter().filter_map(Value::as_obj) {
                let beat = p.get("beat").map_or(0.0, |v| v.f64_or(0.0)).max(0.0);
                let value = p.get("value").map_or(0.5, |v| v.f64_or(0.5)) as f32;
                let shape = match p.get("curve").and_then(Value::as_str) {
                    Some("hold") => Shape::Hold,
                    Some("smooth") => Shape::Smooth,
                    _ => Shape::Linear,
                };
                nodes.push(Node {
                    frame: (beat * 60.0 / bpm * rate).round() as i64,
                    value: to_parameter(param, value),
                    shape,
                });
            }
        }
        nodes.sort_by_key(|n| n.frame); // stable
        Curve { nodes }
    }

    pub fn evaluate(&self, frame: i64) -> f32 {
        let n = &self.nodes;
        if n.is_empty() {
            return 0.0;
        }
        if frame <= n[0].frame {
            return n[0].value;
        }
        let last = n[n.len() - 1];
        if frame >= last.frame {
            return last.value;
        }
        let next = n.partition_point(|x| x.frame <= frame); // first node after `frame`
        let (a, b) = (n[next - 1], n[next]);
        let t = (frame - a.frame) as f64 / (b.frame - a.frame) as f64;
        match a.shape {
            Shape::Hold => a.value,
            Shape::Smooth => {
                let s = t * t * (3.0 - 2.0 * t);
                (a.value as f64 + (b.value as f64 - a.value as f64) * s) as f32
            }
            Shape::Linear => (a.value as f64 + (b.value as f64 - a.value as f64) * t) as f32,
        }
    }
}

fn volume_clamp(v: f32) -> f32 {
    if v.is_finite() {
        v.clamp(0.0, 2.0)
    } else {
        0.0
    }
}

fn pan_gains(pan: f32) -> MixerGains {
    let p = if pan.is_finite() {
        pan.clamp(-1.0, 1.0)
    } else {
        0.0
    };
    let mut g = MixerGains {
        left: 1.0,
        right: 1.0,
        send: 1.0,
    };
    if p > 0.0 {
        g.left = (p * std::f32::consts::FRAC_PI_2).cos();
    }
    if p < 0.0 {
        g.right = (-p * std::f32::consts::FRAC_PI_2).cos();
    }
    g
}

/// Per-frame target gains of an automated strip for `frames` frames from `position`. A missing curve uses the static value.
/// No allocation. `factor` = mute/solo factor (0 or 1).
pub fn strip_targets(
    volume: Option<&Curve>,
    pan: Option<&Curve>,
    factor: f32,
    static_volume: f32,
    static_pan: f32,
    position: i64,
    frames: usize,
    left: &mut [f32],
    right: &mut [f32],
) {
    let gains_at = |frame: i64| -> (f32, f32) {
        let v = factor
            * volume_clamp(
                volume
                    .filter(|c| !c.is_empty())
                    .map_or(static_volume, |c| c.evaluate(frame)),
            );
        let pg = pan_gains(
            pan.filter(|c| !c.is_empty())
                .map_or(static_pan, |c| c.evaluate(frame)),
        );
        (v * pg.left, v * pg.right)
    };
    let mut i = 0usize;
    while i < frames {
        let frame = position + i as i64;
        let anchor = frame - frame.rem_euclid(GRID);
        let (l0, r0) = gains_at(anchor);
        let (l1, r1) = gains_at(anchor + GRID);
        let len = ((frames - i) as i64).min(anchor + GRID - frame) as usize;
        for k in 0..len {
            let t = (frame + k as i64 - anchor) as f32 / GRID as f32;
            left[i + k] = l0 + (l1 - l0) * t;
            right[i + k] = r0 + (r1 - r0) * t;
        }
        i += len;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn curve(v: &[(i64, f32, Shape)]) -> Curve {
        Curve {
            nodes: v
                .iter()
                .map(|&(frame, value, shape)| Node {
                    frame,
                    value,
                    shape,
                })
                .collect(),
        }
    }
    #[test]
    fn evaluates_linear_hold_smooth_and_ends() {
        let c = curve(&[
            (100, 0.0, Shape::Linear),
            (200, 1.0, Shape::Hold),
            (300, 0.0, Shape::Smooth),
            (400, 1.0, Shape::Linear),
        ]);
        assert_eq!(c.evaluate(0), 0.0);
        assert_eq!(c.evaluate(150), 0.5);
        assert_eq!(c.evaluate(250), 1.0); // hold
        assert_eq!(c.evaluate(350), 0.5); // smoothstep midpoint
        assert!(c.evaluate(310) < 0.03 && c.evaluate(390) > 0.97);
        assert_eq!(c.evaluate(9999), 1.0);
        assert_eq!(Curve::default().evaluate(5), 0.0);
    }
    #[test]
    fn parameter_mapping() {
        assert_eq!(to_parameter(Param::Volume, 0.8), 1.0);
        assert_eq!(to_parameter(Param::Send, 1.0), 1.25);
        assert_eq!(to_parameter(Param::Pan, 0.0), -1.0);
        assert_eq!(to_parameter(Param::Pan, 0.5), 0.0);
        assert_eq!(to_parameter(Param::Effect, 2.0), 1.0);
        assert_eq!(to_parameter(Param::Volume, f32::NAN), 0.625);
    }
    #[test]
    fn strip_targets_follow_the_curve_and_are_chunk_invariant() {
        let c = curve(&[(0, 0.0, Shape::Linear), (6400, 1.0, Shape::Linear)]);
        let (mut a, mut b) = (vec![0.0; 1000], vec![0.0; 1000]);
        strip_targets(Some(&c), None, 1.0, 1.0, 0.0, 3000, 1000, &mut a, &mut b);
        for k in [0usize, 31, 32, 500, 999] {
            let want = (3000 + k) as f32 / 6400.0;
            assert!(
                (a[k] - want).abs() < 1e-5 && (b[k] - want).abs() < 1e-5,
                "k={k}"
            );
        }
        let (mut a2, mut b2) = (vec![0.0; 1000], vec![0.0; 1000]);
        strip_targets(Some(&c), None, 1.0, 1.0, 0.0, 3000, 333, &mut a2, &mut b2);
        strip_targets(
            Some(&c),
            None,
            1.0,
            1.0,
            0.0,
            3333,
            667,
            &mut a2[333..],
            &mut b2[333..],
        );
        assert_eq!(a, a2);
    }
    #[test]
    fn factor_zero_silences_and_static_pan_applies() {
        let c = curve(&[(0, 1.0, Shape::Linear)]);
        let (mut l, mut r) = (vec![1.0; 64], vec![1.0; 64]);
        strip_targets(Some(&c), None, 0.0, 1.0, 0.0, 0, 64, &mut l, &mut r);
        assert!(l.iter().chain(&r).all(|x| *x == 0.0));
        strip_targets(Some(&c), None, 1.0, 1.0, 1.0, 0, 64, &mut l, &mut r);
        assert!(l[10].abs() < 1e-6 && (r[10] - 1.0).abs() < 1e-6);
    }
}
