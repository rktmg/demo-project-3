//! Mixer rules: fader/pan/mute/solo → per-strip gains. Written independently from the documented behaviour:
//! solo wins over mute; a folder is a group bus; returns are solo-safe; sends follow the owning strip's audibility.

#[derive(Clone, Debug, Default)]
pub struct MixerTrack {
    pub id: i64,
    pub parent_id: i64,
    pub is_folder: bool,
    pub is_master: bool,
    pub is_return: bool,
    pub mute: bool,
    pub solo: bool,
    pub volume: f32,
    pub pan: f32,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct MixerGains {
    pub left: f32,
    pub right: f32,
    /// 1.0 when the strip's sends are heard, 0.0 when they are silenced with the strip.
    pub send: f32,
}

impl Default for MixerGains {
    fn default() -> Self {
        MixerGains {
            left: 1.0,
            right: 1.0,
            send: 1.0,
        }
    }
}

/// Balance-style pan: the far channel is attenuated with a quarter-cosine curve, the near channel is untouched.
pub fn pan_gains(pan: f32) -> (f32, f32) {
    let p = if pan.is_finite() {
        pan.clamp(-1.0, 1.0)
    } else {
        0.0
    };
    let q = std::f32::consts::FRAC_PI_2;
    if p > 0.0 {
        ((p * q).cos(), 1.0)
    } else if p < 0.0 {
        (1.0, (-p * q).cos())
    } else {
        (1.0, 1.0)
    }
}

/// Pan law (P8). `Balance` is what the engine uses ([`pan_gains`], the JUCE behaviour). The others are offered for later
/// use and are NOT selectable in the app or stored in projects yet.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PanLaw {
    /// The near channel is untouched, the far one fades with a quarter cosine.
    Balance,
    /// Constant power: -3 dB at the centre, both channels follow sine / cosine.
    ConstantPower3,
    /// -4.5 dB at the centre: the geometric mean of the -3 dB and the -6 dB laws.
    ConstantPower45,
    /// -6 dB at the centre, linear: the sum of both channels stays constant.
    Linear6,
}

/// (left, right) gains of `pan` (-1 left .. +1 right; not finite = centre) under `law`.
pub fn pan_gains_law(pan: f32, law: PanLaw) -> (f32, f32) {
    let p = if pan.is_finite() {
        pan.clamp(-1.0, 1.0)
    } else {
        0.0
    };
    let x = (p + 1.0) * 0.5; // 0 left .. 1 right
    match law {
        PanLaw::Balance => pan_gains(p),
        PanLaw::ConstantPower3 => {
            let a = x * std::f32::consts::FRAC_PI_2;
            (a.cos(), a.sin())
        }
        PanLaw::Linear6 => (1.0 - x, x),
        PanLaw::ConstantPower45 => {
            let (cl, cr) = pan_gains_law(p, PanLaw::ConstantPower3);
            let (ll, lr) = pan_gains_law(p, PanLaw::Linear6);
            ((cl * ll).sqrt(), (cr * lr).sqrt())
        }
    }
}

fn sane_volume(v: f32) -> f32 {
    if v.is_finite() {
        v.clamp(0.0, yamaar_core::limits::MAX_VOLUME)
    } else {
        0.0
    }
}

/// `result[i]` belongs to `tracks[i]`.
pub fn compute_mixer_gains(tracks: &[MixerTrack]) -> Vec<MixerGains> {
    let non_master_solo = |t: &&MixerTrack| !t.is_master && t.solo;
    let any_track_solo = tracks.iter().filter(non_master_solo).any(|t| !t.is_return);
    let any_return_solo = tracks.iter().filter(non_master_solo).any(|t| t.is_return);
    let any_solo = any_track_solo || any_return_solo;
    let find = |id: i64| tracks.iter().find(|t| t.id == id);
    let has_solo_child =
        |folder: &MixerTrack| tracks.iter().any(|t| t.parent_id == folder.id && t.solo);

    tracks
        .iter()
        .map(|t| {
            let vol = sane_volume(t.volume);
            let (pl, pr) = pan_gains(t.pan);
            if t.is_master {
                let v = if t.mute { 0.0 } else { vol };
                return MixerGains {
                    left: v * pl,
                    right: v * pr,
                    send: 1.0,
                };
            }
            if t.is_return {
                let silent = (t.mute && !t.solo) || (any_return_solo && !t.solo);
                let v = if silent { 0.0 } else { vol };
                return MixerGains {
                    left: v * pl,
                    right: v * pr,
                    send: 0.0,
                };
            }
            let parent = if t.parent_id >= 0 {
                find(t.parent_id)
            } else {
                None
            };
            let on_solo_path =
                t.solo || parent.is_some_and(|p| p.solo) || (t.is_folder && has_solo_child(t));
            let muted = t.mute && !on_solo_path;
            let silent = muted || (any_solo && !on_solo_path);
            let parent_muted = parent.is_some_and(|p| p.mute && !(p.solo || has_solo_child(p)));
            let v = if silent { 0.0 } else { vol };
            let send_silent = muted || parent_muted || (any_track_solo && !on_solo_path);
            MixerGains {
                left: v * pl,
                right: v * pr,
                send: if send_silent { 0.0 } else { 1.0 },
            }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn t(id: i64) -> MixerTrack {
        MixerTrack {
            id,
            parent_id: -1,
            volume: 1.0,
            ..Default::default()
        }
    }

    #[test]
    fn pan_is_balance_law() {
        assert_eq!(pan_gains(0.0), (1.0, 1.0));
        let (l, r) = pan_gains(1.0);
        assert!(l.abs() < 1e-6 && r == 1.0);
        let (l, r) = pan_gains(-0.5);
        assert!((r - (0.5f32 * std::f32::consts::FRAC_PI_2).cos()).abs() < 1e-7 && l == 1.0);
        assert_eq!(pan_gains(f32::NAN), (1.0, 1.0));
    }

    #[test]
    fn solo_beats_mute_and_silences_others() {
        let mut a = t(1);
        a.mute = true;
        a.solo = true;
        let b = t(2);
        let g = compute_mixer_gains(&[a, b]);
        assert_eq!(g[0].left, 1.0);
        assert_eq!(g[1].left, 0.0);
        assert_eq!(g[1].send, 0.0);
    }

    #[test]
    fn folder_solo_path() {
        let mut f = t(10);
        f.is_folder = true;
        let mut c = t(11);
        c.parent_id = 10;
        c.solo = true;
        let other = t(12);
        let g = compute_mixer_gains(&[f, c, other]);
        assert_eq!(
            g[0].left, 1.0,
            "folder containing a soloed track passes its signal"
        );
        assert_eq!(g[1].left, 1.0);
        assert_eq!(g[2].left, 0.0);
    }

    #[test]
    fn returns_are_solo_safe_but_soloing_one_return_silences_others() {
        let mut ret_a = t(20);
        ret_a.is_return = true;
        let mut ret_b = t(21);
        ret_b.is_return = true;
        let mut tr = t(1);
        tr.solo = true;
        let g = compute_mixer_gains(&[ret_a.clone(), ret_b.clone(), tr.clone()]);
        assert_eq!(g[0].left, 1.0);
        assert_eq!(g[1].left, 1.0);
        ret_a.solo = true;
        tr.solo = false;
        let g = compute_mixer_gains(&[ret_a, ret_b, tr]);
        assert_eq!(g[0].left, 1.0);
        assert_eq!(g[1].left, 0.0);
        assert_eq!(
            g[2].left, 0.0,
            "direct output silenced while a return is soloed"
        );
        assert_eq!(
            g[2].send, 1.0,
            "but its sends keep feeding the soloed return"
        );
    }

    #[test]
    fn muted_folder_silences_children_and_their_sends() {
        let mut f = t(10);
        f.is_folder = true;
        f.mute = true;
        let mut c = t(11);
        c.parent_id = 10;
        let g = compute_mixer_gains(&[f, c]);
        assert_eq!(g[1].send, 0.0);
    }

    #[test]
    fn master_applies_volume_pan_mute() {
        let mut m = t(1);
        m.is_master = true;
        m.volume = 0.5;
        m.pan = 1.0;
        let g = compute_mixer_gains(&[m.clone()]);
        assert!(g[0].left.abs() < 1e-6 && g[0].right == 0.5);
        m.mute = true;
        assert_eq!(compute_mixer_gains(&[m])[0].right, 0.0);
    }

    #[test]
    fn volume_is_sanitised() {
        let mut a = t(1);
        a.volume = f32::NAN;
        let mut b = t(2);
        b.volume = 9.0;
        let g = compute_mixer_gains(&[a, b]);
        assert_eq!(g[0].left, 0.0);
        assert_eq!(g[1].left, 2.0);
    }

    #[test]
    fn pan_laws_have_their_centre_levels() {
        let db = |g: f32| 20.0 * g.log10();
        let (l, r) = pan_gains_law(0.0, PanLaw::Balance);
        assert_eq!((l, r), (1.0, 1.0));
        let (l, r) = pan_gains_law(0.0, PanLaw::ConstantPower3);
        assert!((db(l) + 3.01).abs() < 0.01 && (db(r) + 3.01).abs() < 0.01);
        let (l, r) = pan_gains_law(0.0, PanLaw::Linear6);
        assert!((db(l) + 6.02).abs() < 0.01 && l == r);
        let (l, _) = pan_gains_law(0.0, PanLaw::ConstantPower45);
        assert!((db(l) + 4.5).abs() < 0.1, "{}", db(l));
    }

    #[test]
    fn hard_pan_silences_the_far_side_under_every_law_and_constant_power_holds() {
        for law in [
            PanLaw::Balance,
            PanLaw::ConstantPower3,
            PanLaw::ConstantPower45,
            PanLaw::Linear6,
        ] {
            let (l, r) = pan_gains_law(-1.0, law);
            assert!(l > 0.99 || law == PanLaw::Linear6 && l == 1.0, "{law:?}");
            assert!(r.abs() < 1e-6, "{law:?} far side {r}");
            let (l, r) = pan_gains_law(1.0, law);
            assert!(l.abs() < 1e-6 && r > 0.99, "{law:?}");
            assert_eq!(pan_gains_law(f32::NAN, law), pan_gains_law(0.0, law));
        }
        for i in 0..=20 {
            let p = -1.0 + i as f32 * 0.1;
            let (l, r) = pan_gains_law(p, PanLaw::ConstantPower3);
            assert!((l * l + r * r - 1.0).abs() < 1e-5, "power at {p}");
            let (l, r) = pan_gains_law(p, PanLaw::Linear6);
            assert!((l + r - 1.0).abs() < 1e-6, "sum at {p}");
        }
    }
}
