//! The GUI's display-side effect maths must match the DSP crate exactly.
use yamaar_dsp::params as dp;
use yamaar_ui::fxmath as fm;

#[test]
fn defaults_and_value_maps_match_dsp() {
    for tag in ["eq", "compressor", "reverb", "delay"] {
        assert_eq!(fm::default_params(tag), dp::default_params(tag), "{tag}");
    }
    for n in [0.0f32, 0.13, 0.5, 0.77, 1.0] {
        for i in 0..fm::EQ_PARAMS {
            assert_eq!(fm::eq_value(i, n), dp::eq_value(i, n));
        }
        for i in 0..fm::COMP_PARAMS {
            assert_eq!(fm::comp_value(i, n), dp::comp_value(i, n));
        }
        for i in 0..fm::DELAY_PARAMS {
            assert_eq!(fm::delay_value(i, n), dp::delay_value(i, n));
        }
    }
    let p = dp::default_params("delay").unwrap();
    for bpm in [0.0, 90.0, 128.0] {
        assert_eq!(
            fm::delay_time_seconds(&p, bpm),
            dp::delay_time_seconds(&p, bpm)
        );
    }
}

#[test]
fn response_curves_match_dsp() {
    let mut p = dp::default_params("eq").unwrap();
    p[1] = 0.9;
    p[4] = 0.2;
    p[7] = 0.8;
    p[10] = 0.3;
    p[12] = 0.6;
    for f in [30.0, 100.0, 400.0, 1000.0, 2500.0, 8000.0, 16000.0] {
        let a = fm::eq_response_db(&p, f, 48000.0);
        let b = yamaar_dsp::eq::response_db(&p, f, 48000.0);
        assert!((a - b).abs() < 1e-9, "{f}: {a} vs {b}");
    }
    for inp in [-60.0, -30.0, -18.0, -12.0, 0.0] {
        assert_eq!(
            fm::gain_reduction_db(inp, -18.0, 4.0, 6.0),
            yamaar_dsp::compressor::gain_reduction_db(inp, -18.0, 4.0, 6.0)
        );
    }
}
