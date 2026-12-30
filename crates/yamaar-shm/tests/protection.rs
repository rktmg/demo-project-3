//! S-5: what protects the block's size on each platform, and the macOS shm naming rules (checkable on Linux).
#![cfg(unix)]
use yamaar_shm::{shm_name, SHM_PREFIX};
#[cfg(any(target_os = "linux", target_os = "macos"))]
use yamaar_shm::{Mapping, Protection};

#[test]
fn shm_names_fit_the_macos_limit_and_never_look_like_a_path() {
    // macOS PSHMNAMLEN is 31 bytes, including the leading slash.
    for (pid, n) in [(1, 0), (4_194_304, 99), (u32::MAX, u32::MAX)] {
        let name = shm_name(pid, n);
        assert!(name.starts_with(SHM_PREFIX));
        assert!(name.len() <= 31, "{name} is {} bytes", name.len());
        assert_eq!(
            name.matches('/').count(),
            1,
            "one leading slash only: {name}"
        );
    }
}

#[cfg(target_os = "linux")]
#[test]
fn linux_block_reports_sealed_memfd_and_a_named_file_reports_unprotected() {
    let d = std::env::temp_dir().join(format!("yamaar-prot-{}", std::process::id()));
    std::fs::create_dir_all(&d).unwrap();
    let a = Mapping::create(&d.join("a"), 4096).unwrap();
    assert_eq!(a.protection(), Protection::SealedMemfd);
    let b = Mapping::create_named(&d.join("b"), 4096).unwrap();
    assert_eq!(b.protection(), Protection::Unprotected);
    // A worker-side open of the sealed block cannot make it smaller: the seal is on the file, not the handle.
    let w = Mapping::open(a.path()).unwrap();
    assert_eq!(w.len(), a.len());
    drop((a, b, w));
    let _ = std::fs::remove_dir_all(&d);
}

/// Runs only on a Mac (`cargo test -p yamaar-shm --test protection`); it has NOT been run by the authors (no Mac was available).
#[cfg(target_os = "macos")]
#[test]
fn macos_block_is_fixed_size_and_a_worker_open_sees_the_same_length() {
    let d = std::env::temp_dir();
    // whole pages, as `Config::total_bytes` asks for: macOS rounds the size of such an object up to its page
    const LEN: usize = 16 << 10;
    let a = Mapping::create(&d.join("unused-on-macos"), LEN).unwrap();
    assert_eq!(
        a.protection(),
        Protection::FixedSizeShm,
        "the platform refused to fix the size; the file fallback was used"
    );
    let w = Mapping::open(a.path()).unwrap();
    assert_eq!((w.len(), w.protection()), (LEN, Protection::FixedSizeShm));
    a.write_bytes(0, &[7, 8, 9]);
    let mut got = [0u8; 3];
    w.read_bytes(0, &mut got);
    assert_eq!(got, [7, 8, 9]);
    a.unlink();
    assert!(
        Mapping::open(a.path()).is_err(),
        "the name is gone after unlink"
    );
    assert_eq!(w.len(), LEN, "the mapping outlives the name");
}
