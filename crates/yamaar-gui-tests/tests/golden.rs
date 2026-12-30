//! Visual regression against approved reference frames (CP08am).
//!
//! Each case renders a full Studio frame headless and compares it with a stored reference. The reference is a block-averaged
//! thumbnail (every 8x8 device pixels -> one RGB value, raw `.rgb`, ~40 KB) so it detects layout drift (a region moving, shrinking,
//! disappearing, double scaling) while tolerating anti-aliasing / font-hinting differences between machines.
//!
//! Approve new references after an intentional visual change with:  `YAMAAR_UPDATE_GOLDEN=1 cargo test -p yamaar-gui-tests --test golden`
//! then review the diff of `crates/yamaar-gui-tests/golden/` (and look at the frames) before committing.
use yamaar_app::gui::studio_shell::StudioShell;

const BLOCK: u32 = 8;

struct Case {
    name: &'static str,
    w: u32,
    h: u32,
    scale: f32,
    page: usize,
}

const CASES: &[Case] = &[
    Case {
        name: "studio-1280x720-100",
        w: 1280,
        h: 720,
        scale: 1.0,
        page: 0,
    },
    Case {
        name: "studio-1480x900-100",
        w: 1480,
        h: 900,
        scale: 1.0,
        page: 0,
    },
    Case {
        name: "studio-1366x768-125",
        w: 1366,
        h: 768,
        scale: 1.25,
        page: 3,
    },
    Case {
        name: "studio-1088x612-200",
        w: 1088,
        h: 612,
        scale: 2.0,
        page: 5,
    },
    Case {
        name: "studio-3440x1440-100",
        w: 3440,
        h: 1440,
        scale: 1.0,
        page: 4,
    },
];

/// Block-average a frame (`0xAARRGGBB`) into `(bw, bh, rgb bytes)`.
fn thumbnail(px: &[u32], w: u32, h: u32) -> (u32, u32, Vec<u8>) {
    let (bw, bh) = (w.div_ceil(BLOCK), h.div_ceil(BLOCK));
    let mut out = Vec::with_capacity((bw * bh * 3) as usize);
    for by in 0..bh {
        for bx in 0..bw {
            let (mut r, mut g, mut b, mut n) = (0u32, 0u32, 0u32, 0u32);
            for y in (by * BLOCK)..((by + 1) * BLOCK).min(h) {
                for x in (bx * BLOCK)..((bx + 1) * BLOCK).min(w) {
                    let v = px[(y * w + x) as usize];
                    r += v >> 16 & 255;
                    g += v >> 8 & 255;
                    b += v & 255;
                    n += 1;
                }
            }
            out.extend_from_slice(&[(r / n) as u8, (g / n) as u8, (b / n) as u8]);
        }
    }
    (bw, bh, out)
}

#[test]
fn frames_match_the_approved_references() {
    let update = std::env::var_os("YAMAAR_UPDATE_GOLDEN").is_some();
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("golden");
    let mut failures = Vec::new();
    for c in CASES {
        let (pw, ph) = (
            (c.w as f32 * c.scale).round() as u32,
            (c.h as f32 * c.scale).round() as u32,
        );
        let Some(mut sh) = StudioShell::headless_scaled(pw, ph, c.scale) else {
            eprintln!("SKIP golden: no system font");
            return;
        };
        sh.app.studio.open_page = c.page;
        sh.render();
        let (bw, bh, thumb) = thumbnail(sh.canvas.pixels(), pw, ph);
        let path = dir.join(format!("{}.rgb", c.name));
        if update {
            std::fs::create_dir_all(&dir).unwrap();
            std::fs::write(&path, &thumb).unwrap();
            continue;
        }
        let Ok(reference) = std::fs::read(&path) else {
            failures.push(format!(
                "{}: reference missing ({})",
                c.name,
                path.display()
            ));
            continue;
        };
        if reference.len() != thumb.len() {
            failures.push(format!(
                "{}: size changed ({} -> {} blocks bytes)",
                c.name,
                reference.len(),
                thumb.len()
            ));
            continue;
        }
        let mut sum = 0u64;
        let mut worst = (0u32, 0u32, 0u32);
        let mut bad = 0u32;
        for (i, (a, b)) in reference.chunks(3).zip(thumb.chunks(3)).enumerate() {
            let d: u32 = a
                .iter()
                .zip(b)
                .map(|(x, y)| (*x as i32 - *y as i32).unsigned_abs())
                .sum();
            sum += d as u64;
            if d > 150 {
                bad += 1;
            }
            if d > worst.0 {
                worst = (d, i as u32 % bw, i as u32 / bw);
            }
        }
        let mean = sum as f64 / (bw * bh) as f64 / 3.0;
        // Different fonts (Inter on Linux, fallbacks elsewhere) re-draw text blocks, so single blocks may differ a lot; a layout
        // regression moves whole regions: many blocks change and the mean drifts. Allow < 1 % strongly differing blocks, mean < 1.5.
        let bad_fraction = bad as f64 / (bw * bh) as f64;
        if mean > 1.5 || bad_fraction > 0.01 {
            failures.push(format!(
                "{}: mean drift {mean:.2}, worst block ({}, {}) off by {}",
                c.name,
                worst.1 * BLOCK,
                worst.2 * BLOCK,
                worst.0
            ));
        }
    }
    assert!(
        failures.is_empty(),
        "visual regressions:\n{}",
        failures.join("\n")
    );
}
