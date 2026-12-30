# ADR-0015: macOS host/worker block is a POSIX shm object whose size is observed to be fixed

Status: accepted (compile-checked on macOS targets; NOT run on macOS). Supplements ADR-0014.
Context: ADR-0014 seals the Linux memfd; the macOS fallback was a plain file that a peer could shrink (SIGBUS in the host) - residual S-5.
Decision: on macOS `Mapping::create` makes a `shm_open` object (0600, exclusive, name `/yamaar.<pid>.<n>`, <= 31 bytes), sizes it once, then **verifies at runtime** that shrink and grow are refused and `fstat` still reports the size; otherwise it unlinks it and falls back to the file, reported as `Protection::Unprotected`. Workers open it by name through `Mapping::open`. The name is unlinked once both sides map it.
Alternatives rejected: Mach `vm_remap` / memory-entry ports (needs Mach IPC and port passing - large unsafe surface, unverifiable here); copy-in/validated read only (changes the zero-copy audio path); trusting documented XNU behaviour without a runtime check (would claim protection nobody observed).
Consequences: the guarantee is measured on the machine it runs on; if macOS changes, behaviour degrades visibly. Windows keeps no shared block (out-of-process hosting unsupported). Same decision pattern for S-6: raw pointer + short-lived places in `wndproc` (see SECURITY_REMEDIATION.md).
