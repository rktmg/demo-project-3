//! S-6 regression: the Win32 window procedure must never hold a `&mut Shared` across a call that re-enters it.
//! win32.rs only compiles on Windows, so this audits its source text on every OS (a source audit, not a Windows run).
fn wndproc_body() -> String {
    let src = include_str!("../src/win32.rs");
    let a = src
        .find("unsafe extern \"system\" fn wndproc")
        .expect("wndproc present");
    let rest = &src[a..];
    let end = rest.find("\n}\n").expect("wndproc end");
    rest[..end].to_string()
}

#[test]
fn wndproc_never_forms_a_long_lived_mutable_reference() {
    let body = wndproc_body();
    for bad in [
        "&mut *sh",
        "&mut *(sh",
        "let sh = &mut",
        "let shared = &mut",
    ] {
        assert!(
            !body.contains(bad),
            "wndproc must keep `sh` a raw pointer; found `{bad}`"
        );
    }
}

#[test]
fn wndproc_accesses_state_only_through_short_lived_places() {
    let body = wndproc_body();
    // Any bare `sh.field` (auto-deref of a reference) would mean a held reference again.
    let bare = body
        .match_indices("sh.")
        .filter(|(i, _)| !body[*i..].starts_with("sh.is_null()"))
        .filter(|(i, _)| {
            !body[..*i].ends_with(['(', '*', '.']) && !body[..*i].ends_with(char::is_alphanumeric)
        })
        .count();
    assert_eq!(bare, 0, "bare `sh.` access in wndproc");
    assert!(
        body.matches("(*sh).").count() > 20,
        "state accesses expected"
    );
}

/// C11.1: the owner of the shared state must not be a `Box` / reference either - a `Box<Shared>` field or a `&mut *shared` raw
/// pointer derived from a live box is invalidated by the next direct access (Stacked Borrows), and the window procedure keeps using
/// the pointer it stored in the window's user data.
#[test]
fn the_window_owns_the_shared_state_through_a_raw_pointer_freed_in_drop() {
    let src = include_str!("../src/win32.rs");
    assert!(
        !src.contains("shared: Box<Shared>"),
        "the window struct must not hold a Box<Shared>"
    );
    assert!(
        !src.contains("&mut *shared"),
        "no reference may be derived from the allocation"
    );
    assert!(src.contains("shared: *mut Shared"));
    assert!(
        src.contains("Box::into_raw(Box::new(Shared"),
        "allocated with into_raw"
    );
    assert_eq!(
        src.matches("Box::from_raw(").count(),
        2,
        "freed exactly twice: the failed-create path and Drop"
    );
    let drop_at = src.find("impl Drop for Win32Window").expect("Drop");
    let destroy = src[drop_at..]
        .find("DestroyWindow")
        .expect("DestroyWindow in Drop");
    let free = src[drop_at..].find("Box::from_raw").expect("free in Drop");
    assert!(
        free > destroy,
        "the allocation is freed only after the window is destroyed"
    );
}
