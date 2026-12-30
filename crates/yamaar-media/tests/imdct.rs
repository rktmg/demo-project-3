use yamaar_media::vorbis::Imdct;
#[test]
fn fast_imdct_equals_the_definition() {
    for n in [64usize, 128, 256, 2048] {
        let x: Vec<f32> = (0..n / 2)
            .map(|i| ((i * 37 % 101) as f32 - 50.0) / 50.0)
            .collect();
        let a = Imdct::new(n).inverse(&x);
        let b = Imdct::inverse_naive(&x, n);
        let worst = a
            .iter()
            .zip(&b)
            .map(|(p, q)| (p - q).abs())
            .fold(0.0f32, f32::max);
        assert!(worst < 1e-3, "n={n}: {worst}");
    }
}
