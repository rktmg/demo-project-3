//! The approved look of a part of the interface (the YamAar Signature, ADR-0019).
//!
//! Until 2026-12-24 these parts were compared with captures of the original application (`ui-spec/oracle-*.rgb`). The owner
//! then approved a look of its own, so the reference is now the approved drawing: `golden/look/<name>.rgb`, one colour for
//! each block of 4 x 4 pixels. Where things are is not checked here but by the layout lock (`layout_lock.rs`), whose places
//! were recorded from the last version that matched the captures.
//!
//! After an approved change of the look: `YAMAAR_UPDATE_GOLDEN=1 cargo test -p yamaar-gui-tests`, then look at the pictures and
//! review the diff of `golden/`.
use yamaar_gfx::Canvas;

const BLOCK: u32 = 4;
/// Mean difference of a colour channel over the part. The captures were allowed 1 to 14.
const MEAN: f32 = 0.8;
/// A single block: a letter or an edge that is missing or in another place.
const WORST: u8 = 40;

pub fn check(name: &str, c: &Canvas, (x0, y0, w, h): (u32, u32, u32, u32)) {
    let px = c.pixmap();
    let mut now = Vec::new();
    for by in (0..h).step_by(BLOCK as usize) {
        for bx in (0..w).step_by(BLOCK as usize) {
            let (mut sum, mut n) = ([0u32; 3], 0);
            for y in by..(by + BLOCK).min(h) {
                for x in bx..(bx + BLOCK).min(w) {
                    let v = px.get(x0 + x, y0 + y);
                    for (s, shift) in sum.iter_mut().zip([16, 8, 0]) {
                        *s += v >> shift & 255;
                    }
                    n += 1;
                }
            }
            now.extend(sum.map(|s| (s / n) as u8));
        }
    }
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("golden/look")
        .join(format!("{name}.rgb"));
    if std::env::var_os("YAMAAR_UPDATE_GOLDEN").is_some() {
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(&path, &now).unwrap();
        return;
    }
    let approved = std::fs::read(&path).expect("the approved look");
    assert_eq!(approved.len(), now.len(), "{name}: another size");
    let off = approved.iter().zip(&now).map(|(a, b)| a.abs_diff(*b));
    let mean = off.clone().map(f32::from).sum::<f32>() / now.len() as f32;
    let worst = off.max().unwrap_or(0);
    assert!(
        mean < MEAN && worst < WORST,
        "{name}: mean difference {mean:.2}, the worst block is off by {worst}"
    );
}
