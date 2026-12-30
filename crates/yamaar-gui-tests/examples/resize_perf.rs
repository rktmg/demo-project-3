//! Resize / render timing (CP08am performance review). Run: `cargo run --release -p yamaar-gui-tests --example resize_perf`
//! Prints milliseconds per operation; numbers are machine-specific and are NOT a pass/fail gate.
use std::time::Instant;
use yamaar_app::gui::studio_shell::StudioShell;

fn ms(t: Instant, n: u32) -> f64 {
    t.elapsed().as_secs_f64() * 1000.0 / n as f64
}

fn main() {
    println!(
        "size@scale        first_render  steady_render  resize+render  live_redraw(copy)  frame_MB"
    );
    for &(w, h, s) in &[
        (1280u32, 720u32, 1.0f32),
        (1480, 900, 1.0),
        (1920, 1080, 1.0),
        (1920, 1080, 1.5),
        (2560, 1440, 2.0),
        (3440, 1440, 1.0),
    ] {
        let (pw, ph) = ((w as f32 * s) as u32, (h as f32 * s) as u32);
        let Some(mut sh) = StudioShell::headless_scaled(pw, ph, s) else {
            println!("no system font");
            return;
        };
        let t = Instant::now();
        sh.render();
        let first = ms(t, 1);
        let n = 20;
        let t = Instant::now();
        for _ in 0..n {
            sh.render();
        }
        let steady = ms(t, n);
        // alternate two sizes so every iteration really resizes (canvas realloc + relayout) and renders
        let t = Instant::now();
        for i in 0..n {
            let d = if i % 2 == 0 { 17 } else { 0 };
            sh.resize_physical(pw - d, ph - d);
            sh.render();
        }
        let resize = ms(t, n);
        let t = Instant::now();
        for _ in 0..n {
            let f = sh.live_redraw(pw, ph, s).unwrap();
            std::hint::black_box(&f);
        }
        let live = ms(t, n);
        println!(
            "{w}x{h}@{s:<4}   {first:>10.2}   {steady:>11.2}   {resize:>12.2}   {live:>15.2}   {:>8.1}",
            (pw * ph * 4) as f64 / 1e6
        );
    }
}
