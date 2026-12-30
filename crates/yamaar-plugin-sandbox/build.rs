//! Works out the **build identity** the application and `yamaar-plugin-worker` compare before any plug-in is loaded.
//!
//! It is a 64-bit hash of the sources that decide how a worker behaves (`WORKER_CRATES`: manifests, `src/`, this file), the
//! package version and the target. Both programs get it from this one crate, so they carry the same number exactly when they
//! were built from the same worker sources; nobody has to remember to raise a version. `src/build_id.rs` holds the result.
//! `tests/dependency_guard.rs` checks that every crate the worker links is in the list.
use std::path::{Path, PathBuf};

const WORKER_CRATES: [&str; 6] = [
    "yamaar-core",
    "yamaar-midi",
    "yamaar-plugin-host",
    "yamaar-plugin-sandbox",
    "yamaar-plugin-worker",
    "yamaar-shm",
];

fn files(dir: &Path, out: &mut Vec<PathBuf>) {
    let list = std::fs::read_dir(dir).unwrap_or_else(|e| panic!("{}: {e}", dir.display()));
    for e in list.flatten() {
        let p = e.path();
        if p.is_dir() {
            files(&p, out);
        } else {
            out.push(p);
        }
    }
}

/// FNV-1a, 64 bit: it tells builds apart, it is not a security measure.
fn feed(h: &mut u64, bytes: &[u8]) {
    for b in bytes {
        *h = (*h ^ u64::from(*b)).wrapping_mul(0x0000_0100_0000_01b3);
    }
}

fn main() {
    let here = PathBuf::from(std::env::var_os("CARGO_MANIFEST_DIR").expect("cargo sets it"));
    let crates = here.parent().expect("crates/").to_path_buf();
    let mut h = 0xcbf2_9ce4_8422_2325u64;
    for k in ["CARGO_PKG_VERSION", "TARGET"] {
        feed(&mut h, std::env::var(k).unwrap_or_default().as_bytes());
        feed(&mut h, b"\0");
    }
    for name in WORKER_CRATES {
        let root = crates.join(name);
        let mut list = vec![root.join("Cargo.toml")];
        files(&root.join("src"), &mut list);
        if root.join("build.rs").is_file() {
            list.push(root.join("build.rs"));
        }
        println!("cargo:rerun-if-changed={}", root.join("src").display());
        for f in &list {
            println!("cargo:rerun-if-changed={}", f.display());
        }
        // the same order and the same bytes on every system: `/` in names, no `\r`
        let mut named: Vec<(String, PathBuf)> = list
            .into_iter()
            .map(|f| {
                let rel = f.strip_prefix(&crates).expect("inside crates/");
                let parts: Vec<_> = rel
                    .iter()
                    .map(|c| c.to_string_lossy().into_owned())
                    .collect();
                (parts.join("/"), f)
            })
            .collect();
        named.sort();
        for (rel, f) in named {
            let mut bytes = std::fs::read(&f).unwrap_or_else(|e| panic!("{}: {e}", f.display()));
            bytes.retain(|b| *b != b'\r');
            feed(&mut h, rel.as_bytes());
            feed(&mut h, &(bytes.len() as u64).to_le_bytes());
            feed(&mut h, &bytes);
        }
    }
    println!("cargo:rustc-env=YAMAAR_WORKER_BUILD_ID={}", h.max(1));
}
