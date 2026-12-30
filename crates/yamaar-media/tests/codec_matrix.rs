//! Every fixture of every supported family through its decoder under damage: no input may panic or hang. (The correctness
//! comparisons with ffmpeg live in the per-codec tests; this is the robustness half, which found a real panic: a reserved AAC
//! spectral codebook index.) Deterministic: a fixed xorshift picks the positions.
use yamaar_media::{aac, aiff, alac, au, caf, flac, mp3, vorbis, wav};

fn dir() -> std::path::PathBuf {
    std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/codec")
}

fn decode(ext: &str, b: &[u8]) -> bool {
    match ext {
        "wav" => wav::read(b).is_ok(),
        "aif" | "aiff" => aiff::read(b).is_ok(),
        "flac" => flac::read(b).is_ok(),
        "ogg" => vorbis::read(b).is_ok(),
        "mp3" => mp3::read(b).is_ok(),
        "aac" => aac::read(b).is_ok(),
        "m4a" => aac::read(b).is_ok() || alac::read_m4a(b).is_ok(),
        "au" => au::read(b).is_ok(),
        "caf" => caf::read(b).is_ok(),
        _ => false,
    }
}

struct Rng(u64);
impl Rng {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }
}

#[test]
fn damaged_files_of_every_family_never_panic() {
    let mut rng = Rng(0x9e37_79b9_7f4a_7c15);
    let mut files = 0;
    let mut damaged = 0;
    let mut families = std::collections::BTreeSet::new();
    for e in std::fs::read_dir(dir()).unwrap() {
        let p = e.unwrap().path();
        let ext = p
            .extension()
            .and_then(|x| x.to_str())
            .unwrap_or("")
            .to_string();
        if !matches!(
            ext.as_str(),
            "flac" | "ogg" | "mp3" | "aac" | "m4a" | "au" | "caf"
        ) {
            continue;
        }
        let orig = std::fs::read(&p).unwrap();
        // the pristine file must decode (ALAC in M4A included)
        assert!(decode(&ext, &orig), "{p:?} does not decode");
        families.insert(ext.clone());
        files += 1;
        for round in 0..6 {
            let mut b = orig.clone();
            match round {
                0 => b.truncate(orig.len() / 2),
                1 => b.truncate(orig.len().min(64)),
                2 => {
                    for _ in 0..8 {
                        let i = (rng.next() as usize) % b.len().min(256);
                        b[i] ^= 1 << (rng.next() % 8);
                    }
                }
                _ => {
                    for _ in 0..16 {
                        let i = (rng.next() as usize) % b.len();
                        b[i] ^= 1 << (rng.next() % 8);
                    }
                }
            }
            if std::env::var("MATRIX_TRACE").is_ok() {
                eprintln!("{p:?} round {round}");
            }
            let _ = decode(&ext, &b); // an error or a short / odd result is fine, a panic is not
            damaged += 1;
        }
    }
    assert!(files >= 100, "{files} fixtures");
    assert_eq!(families.len(), 7, "{families:?}");
    eprintln!("{files} fixtures, {damaged} damaged decodes, no panic");
}
