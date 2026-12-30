# Performance and real-time measurements

Everything here is from **2-vCPU cloud virtual machines with no sound card**. None of it proves behaviour on real audio hardware, on Windows, or on macOS.

## What is asserted by tests

* No allocation on the audio thread in the live render path (`crates/yamaar-plugin-engine/tests/rt_soak.rs`, `crates/yamaar-tests/tests/realtime_safety.rs`, `crates/yamaar-gui-tests/tests/alloc_free_render.rs`).
* `rt_soak.rs` also asserts: no dropped MIDI-out messages, p50 render time below half a block, p99 below a block, resident memory growth below 8 MiB. Deadline misses are **reported, not asserted** (they depend on machine load).

## Measured (historical records, this machine only)

Whole-mixer soak, release build, 48 kHz, 512-frame blocks, 20,000 blocks (213 s of audio), 5 hosted fixture plug-ins, compressor side-chain, send, live input and notes:

| Run | p50 | p99 | p99.9 | max | misses of the 10,667 µs budget | audio-thread allocations |
|---|---|---|---|---|---|---|
| 1 | 84.0 µs | 165.8 µs | 226.5 µs | 933.7 µs | 0 | 0 |
| 2 | 74.7 µs | 154.9 µs | 204.2 µs | 515.2 µs | 0 | 0 |
| 3 | 72.0 µs | 134.3 µs | 185.6 µs | 2048.1 µs | 0 | 0 |

Out-of-process worker (futex wake-up instead of polling): idle worker CPU 10.00 % → 0.75 %; command round trip p50 289 µs → 95 µs (1500 samples). The audio thread issues a non-blocking `futex_wake` only if the worker sleeps; it never waits.

Source: the previous `REALTIME_MEASUREMENTS` document (kept in the documentation backup, not in this tree), measured by `rt_soak.rs` and `remote_rt.rs`. Re-run with `YAMAAR_EVIDENCE_DIR=<dir> cargo test --release -p yamaar-plugin-engine --test rt_soak -- --nocapture`.

## Editing large songs (2026-12-26)

Release build, one Linux machine with two cores, no sound card. "Before" is `0cdc887`, "after" the branch with [ADR-0029](../decisions/ADR-0029-one-project-copy-on-write.md) and [ADR-0030](../decisions/ADR-0030-clips-without-a-track.md). Medians in milliseconds, measured through the application as a person uses it (command, undo step, screen model), without drawing.

| | 256 clips | 5000 clips, 100,000 notes | 10,000 clips, 400,000 notes |
|---|---|---|---|
| Rename a track (typed command) | 6.4 → **0.31** | 186 → **8.2** | 702 → **24** |
| Undo it | → 0.30 | → 8.2 | → 24 |
| Duplicate a clip (change made in the view) | → 0.71 | 38.7 → **14.7** | → 37 |
| Move all clips | → 0.43 | → 11.6 | → 32 |
| The command alone, without the screen | → 0.007 | 126 → **0.03** | → 0.04 |
| A frame in which nothing changes | → 0.07 | 3.0 → **1.9** | → 6.8 |
| One more copy of the project (for undo, saving, the engine) | | 90 ms, 101 MB → **0.01 ms, 0 MB** | 392 MB → **0** |

What is left grows with the number of clips because the screen model is still built for all of them, not only for the visible ones.

## Benchmark investigation (Campaign 11.1)

`callback_bench.rs` times `process` back to back at 256 frames / 48 kHz (budget 5333 µs). The investigation and its raw data are in [../testing/evidence/campaign-11-1/BENCHMARK_INVESTIGATION.md](../testing/evidence/campaign-11-1/BENCHMARK_INVESTIGATION.md). Summary of what it supports:

* 148 over-budget blocks outside the deliberate overload scenario were attributed per block: **no lock contention, no page faults, no allocation** (direct per-block counters).
* Misses under `chrt -f 50` are a measurement artefact of Linux real-time throttling of a 100 %-busy benchmark thread.
* A group of misses with no OS event is consistent with hypervisor steal but **unproven**.
* The benchmark times a test thread, not a sound-card callback. Bare-metal numbers do not exist.

Run it: `YAMAAR_BENCH_OUT=<dir> cargo test --release -p yamaar-plugin-engine --test callback_bench -- --nocapture` (run from the workspace so the worker binary is found).

## Not measured

Real device latency and xruns, hours-long soaks, memory with real third-party plug-ins, bare-metal or Windows/macOS timing.

## Rules for performance work

1. Measure before and after with the benchmark above; keep raw output.
2. Do not trade real-time safety for speed (see [../architecture/AUDIO-ENGINE.md](../architecture/AUDIO-ENGINE.md)).
3. Never claim a number from this machine as a general guarantee.
