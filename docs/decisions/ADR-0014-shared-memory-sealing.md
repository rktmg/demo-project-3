# ADR-0014: The host/worker shared block is a sealed, private, anonymous file

Status: Accepted (Campaign 10)

## Context
A hosted plug-in runs in a separate worker process so that a crashing or hostile plug-in cannot take the DAW down (CP09f). The two processes share one memory block (`yamaar-shm`). Campaign 10 found two defects in how that block was created (tests `crates/yamaar-shm/tests/truncate.rs`, which failed before the change):
- **S-1 (high, availability):** the block was an ordinary file under /dev/shm mapped `MAP_SHARED` by both sides. The worker holds the same file open read-write, so it can `ftruncate` it; the host's next access to a page past the new end raises SIGBUS and kills the whole application (or its audio thread). The sandbox boundary did not protect the host from the plug-in's process.
- **S-2 (low, confidentiality):** the file was created with the process umask (mode 0644 here): another local user could read the audio and the plug-in state that pass through it.

## Decision
1. On Linux (x86-64, aarch64) `Mapping::create` makes a `memfd_create` file (close-on-exec) and applies `F_SEAL_SHRINK | F_SEAL_GROW | F_SEAL_SEAL` before mapping it. Nobody - the worker included - can resize it. It has no name in any directory; its path is `/proc/<host pid>/fd/<n>` (the host keeps the descriptor open for the life of the mapping), which only a process of the same user can open. The worker is started with that path and opens it as before.
2. Where memfd is unavailable (other Unix, old kernels, a seccomp filter) `create` falls back to `create_named`: an exclusive file, **mode 0600**. The fallback still cannot be sealed: a peer that has the file open can shrink it. This is a known residual risk on macOS (see KNOWN_LIMITATIONS).
3. Windows has no shared block at all (`map_other.rs` is a stub that reports "unavailable"), so out-of-process hosting is not offered there.
4. The worker's reads and the host's reads of the block remain defensive (clamped, `done_is_plausible`); the seal removes the one failure that defensive reads cannot (a hardware fault on an unmapped page).

## Verified behaviour
`truncate.rs` (a child process: a worker-style handle tries to shrink and grow the block; the host then reads its far end - survives, the shrink is refused), `link.rs` (sealed block opens by `path()`, no name is left in the shared directory, resize refused), `hostile_ipc.rs` (a real worker process with the real fixture plug-in while a thread writes 93 million random or nasty words over the whole block: no crash, p99 19 us / max 194 us per `process` call, no non-finite sample reached the mixer), `lifecycle_leaks.rs` (20 create/use/drop cycles: no descriptor, thread, zombie or named block left), valgrind memcheck of the shm and VST3-host tests (no errors). Linux only. Not verified: macOS fallback, any Windows behaviour, third-party plug-ins.
