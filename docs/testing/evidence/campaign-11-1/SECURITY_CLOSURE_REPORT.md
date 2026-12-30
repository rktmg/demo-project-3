# Campaign 11.1: security closure of S-5 (macOS shared memory) and S-6 (Win32 window procedure)

Scope: review of the Campaign 11 remediation for implementation correctness, failure handling, resource cleanup and regression coverage. The Linux security tests were not touched and still pass (full runs A, B, serial 1 and 2 in `FAILURE_ROOT_CAUSE_REPORT.md`).

## How to read the evidence: three kinds of test, never mixed
| Label | What it is | Runs where | What it proves |
|---|---|---|---|
| **Source audit** | a test that reads the Rust source and checks a structural property | Linux (and anywhere) | the property is present in the text; **not** that the OS behaves as intended |
| **Cross-target compile check** | `cargo check -Zbuild-std --target <triple>` | Linux | the code type-checks for macOS/Windows; no link, no run |
| **Native runtime test** | a test that executes on the target OS | **not run in 11.1** (no Windows/macOS machine) | actual behaviour; to be produced with `scripts/verify_external.*` |

## S-5: macOS shared memory (`crates/yamaar-shm`)
**Problem (Campaign 11).** On macOS a POSIX `shm_open` object can only be sized once, and a mapping can be created over an object whose size another process set differently. The file-backed fallback could not offer the same guarantee.
**Implementation reviewed.**
- `create_posix_shm`: `shm_open(O_RDWR|O_CREAT|O_EXCL, 0600)` under a per-process name `shm_name(pid, counter)`; a name left by a crashed earlier run (`EEXIST`) makes it take the next counter, at most 16 tries. The length is converted with checked arithmetic (`try_from`, `checked_mul`; an overflowing length returns `None`, no wrap-around).
- The object is sized once (`ftruncate(len)`); the code then **tests the property it relies on**: shrinking to `len/2` and growing to `2*len` must both be refused, and the file size must equal `len` exactly. Any other result: `shm_unlink`, return `None`, and the caller falls back to the plain file, reported as `Protection::Unprotected` (never claimed as protected).
- `Link::open` demands an **exact** size match, so a peer that created a smaller or larger object is rejected.
- Cleanup: the descriptor is owned by a `File` (closed on every path); `undo()` unlinks the name when sizing or mapping fails; the owner unlinks the name in `Drop`.
- API surface: `Mapping::protection()`, `shm_name`, `SHM_PREFIX` ("/yamaar.").
**Failure handling reviewed.** `shm_open` exhausted, an overflowing length, a resize that is not refused, a size mismatch and a mapping failure each return `None` (fallback) after unlinking the name; none panics.
**Evidence.**
- Linux tests in `crates/yamaar-shm/tests/protection.rs`: shm names fit the macOS name limit and never look like a path; a Linux block reports sealed memfd and a named file reports `Unprotected`. These exercise the shared naming/reporting code, not the macOS `shm_open` path.
- Cross-target compile check: `check-aarch64-apple-darwin.log`, `check-x86_64-apple-darwin.log` (type-check only).
- **Native macOS runtime test: written, never executed.** It is `#[cfg(target_os = "macos")]` and is run by `scripts/verify_external.sh`. **S-5 is therefore closed at implementation + compile level; runtime closure on macOS is open until that log exists.**

## S-6: Win32 window procedure re-entrancy (`crates/yamaar-window/src/win32.rs`)
**Problem (Campaign 11).** The window procedure kept the window state as a Rust reference derived from a pointer; Win32 re-enters the window procedure (for example from `SetWindowPos` or `DestroyWindow` called inside a handler), so a live `&mut` plus a nested call is undefined behaviour in Rust.
**Implementation reviewed (11.1 strengthened it).**
- The window owns its state through a raw `*mut Shared` created with `Box::into_raw`; it is freed exactly once in `Drop`, **after** `DestroyWindow` has returned (no message can arrive for a freed state). If `CreateWindowExW` fails, the box is reclaimed immediately.
- The window procedure never forms `&mut Shared` that lives across a call that can re-enter; it uses short-lived field accesses `(*sh).field`, each ending before any Win32 call.
- The owner methods (`size`, `scale_factor`, `poll_events`, `present`, `is_frameless`, `set_cursor`) use the same field-access discipline through `self.shared`.
**Evidence.**
- **Source audit** (not a Windows run): `crates/yamaar-window/tests/win32_reentrancy_audit.rs`, 3 tests: no `&mut *sh` in the window procedure; no bare `sh.` reference use (only `sh.is_null()`); the owner is a raw pointer that `Drop` frees.
- Cross-target compile check for `x86_64-pc-windows-msvc` passes (`check-x86_64-pc-windows-msvc.log`); it caught field accesses that a text substitution had missed, which were fixed.
- **No Windows execution happened.** `x86_64-pc-windows-gnu` could not be checked (no `dlltool`, target download refused). **S-6 is closed at implementation + source-audit + compile level; Windows runtime closure is open.**

## Linux security
Unchanged. All security and migration regression tests are inside the full workspace runs, which passed.

## Open items (need a Windows or macOS machine)
1. macOS: run `scripts/verify_external.sh`; the S-5 native test must be PASS in step 08.
2. Windows: run `scripts/verify_external.ps1`; open and close an editor window and the window tests; check there is no crash at close.
3. A reviewer who has Windows/macOS should read the S-5/S-6 diffs; a source audit is not a substitute for a re-entrancy run under the real message pump.
