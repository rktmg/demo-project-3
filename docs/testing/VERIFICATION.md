# Verification status

What has actually been verified, by what, and where. "Evidence" means a log or report that exists. Statements without a log in this source tree are **UNVERIFIED**.

## Verification ladder (from the Campaign 11.1 platform report)

Detail and caveats: [evidence/campaign-11-1/PLATFORM_REPORT.md](evidence/campaign-11-1/PLATFORM_REPORT.md).

| Platform | Cross-check | Native build | Headless launch | Window launch | Runtime tests | Hardware | Third-party VST3 |
|---|---|---|---|---|---|---|---|
| Linux x86_64 | n/a | VERIFIED | VERIFIED | VERIFIED (X11, Xvfb, synthetic input) | VERIFIED | NOT VERIFIED | NOT VERIFIED |
| Windows MSVC | done (0 errors, 0 warnings) | not done | not done | not done | not done | not done | not done |
| Windows GNU | n/a | built and linked on Linux (MinGW) | under Wine 9 | under Wine 9 (synthetic input) | under Wine 9, see below | NOT VERIFIED | under Wine 9 ([PLUGIN-HOST.md](../architecture/PLUGIN-HOST.md)) |
| macOS aarch64 / x86_64 | done (0 errors, 0 warnings) | not done | not done | not done | not done | not done | not done |

"Cross-check" is `cargo check -Zbuild-std=std,panic_abort --target <triple> --workspace --all-targets` with a std source reconstructed in the sysroot. It type-checks; it does not link or run.

## Test results on record (measured plug-in preparation, 2026-12-29)

Run on the uncommitted working tree of the local branch `seamless-reorder`, from `main` at `bee867f`, on a Linux x86_64 virtual machine with 2 CPUs and no GPU; Windows programs under Wine 9 (cross-built with rustc 1.91.1). **No run on real Windows or macOS, no audio or MIDI hardware, no third-party plug-in; nobody has listened.**

| Run, on the final source | Result |
|---|---|
| `cargo fmt --all -- --check`, `cargo clippy --workspace --all-targets --locked -- -D warnings` | exit 0 |
| `xvfb-run -a cargo test --workspace --release --locked --no-fail-fast` | exit 0; 3409 passed, 0 failed, 5 ignored |
| the same without `--release`, with `CARGO_PROFILE_DEV_DEBUG=0 CARGO_INCREMENTAL=0` | exit 0; 3409 passed, 0 failed, 5 ignored |
| `cargo build --workspace --release --locked` | exit 0 |
| `cargo check -p yamaar-window -p yamaar-audio-io -p yamaar-midi-io --features check-foreign-backends --locked` | exit 0; type check only |
| `cargo-1.91 check --workspace --all-targets --locked -Zbuild-std` for `aarch64-apple-darwin` and `x86_64-apple-darwin` | exit 0; type check only |
| `cargo-1.91 build --workspace --release --locked` for `x86_64-pc-windows-gnu` | exit 0; cross-build |
| `cargo-1.91 test --workspace --release --locked --no-fail-fast --lib --bins --tests` for that target, under Wine 9 | exit 0; 3277 passed, 0 failed, 4 ignored; not native Windows |
| `insert_reorder_warning` (release) with a PulseAudio null sink | passed; "The new plug-in order is playing.", prepared beside the old order |
| `hosted_lifecycle`, `hosted_transition` and `yamaar-plugin-engine` `live_lifecycle` (real worker processes), repeated for about 9 minutes | 11 rounds, none failed |

The stress run is a short repetition, not a soak of hours.

### What was checked

* `probe.rs` (engine): what a stand-in remembers is found (nothing, a fixed number of frames, a slow decay, output that never repeats), and a changed setting forgets the answer.
* `hosted_lifecycle.rs`: the wait is as long as what was measured; a measurement that arrives during the wait ends it; an instance that stops working during the wait does not take over, and that wait ends; built-in effects keep what they heard; the built-in effects in front of the new order run once and the result is exact (the test failed without the sharing, after 168000 frames); many edits during waits leave nothing waiting.
* `live_lifecycle.rs`: a real worker's memory is measured and a stale answer is dropped; a second instance that dies gives way to the running one; shutting down ends a measurement.
* `insert_reorder_warning.rs`: quick undo and redo during preparation leaves no "Preparing" status behind.

A measurement shows what two fresh instances did with one test signal. It does not show that the running instance holds the same state, and slow movement of a plug-in's own (LFO, random) is reported, not matched.

### Callback time

`callback_timing`, `LiveEngine::process` called directly, **no audio device**, `YAMAAR_TIMING_TRIALS=30 chrt -f 80 taskset -c 1`, release; 1, 4 and 8 tracks, 44.1, 48 and 96 kHz, 32 to 512 frames. The stand-ins do no work. `warm` and `warm-end` are new orders with second instances, over the whole wait and change-over (the harness's stand-ins have no measurement, so the wait is the fixed one, the longest case). In `warm` built-in effects and plug-ins both move, so every chain runs twice; in `warm-end` only the two plug-ins move, behind four built-in effects that run once for both. "Late" counts callbacks over the deadline by wall time / also by CPU time.

| change | worst repeatable CPU / deadline | worst CPU p99 / deadline | late during changes | late with no change |
|---|---|---|---|---|
| copy | 0.52 | 0.41 | 7 / 2 of 205290 | 2 / 1 |
| copy-all | 0.56 | 0.54 | 14 / 5 of 136860 | 11 / 6 |
| plugins | 0.42 | 0.37 | 8 / 7 of 205290 | 4 / 0 |
| remove | 0.40 | 0.49 | 7 / 3 of 205290 | 1 / 0 |
| replace | 0.49 | 0.40 | 1 / 1 of 205290 | 3 / 2 |
| bypass | 0.41 | 0.54 | 12 / 7 of 205290 | 4 / 1 |
| mixed | 0.47 | 0.79 | 49 / 46 of 205290 | 1 / 0 |
| warm | 0.95 | 0.97 | 274 / 243 of 435681 | 26 / 15 |
| warm-end | 0.54 | 0.55 | 23 / 13 of 435681 | 96 / 87 |

This run had more late callbacks than the one recorded below, also with no change. To compare the code with less of the machine's drift in it, a timing program built from the source before this work and one built from the final source were run in turns, four times each, at 8 tracks, 96 kHz (`warm` only shown):

| frames | late by wall in each of four runs, before | after | mean CPU per callback, before | after |
|---|---|---|---|---|
| 32 (38250 callbacks a run) | 1509, 32, 4189, 2802 | 794, 353, 84, 12 | 173-217 µs | 173-196 µs |
| 64 (19125 callbacks a run) | 896, 333, 12, 501 | 235, 61, 29, 14 | 338-410 µs | 338-372 µs |

The counts differ between runs of the same program by two orders of magnitude, so they do not measure an improvement. What they show: the new source was lower in 6 of 8 pairs, its mean CPU time is no higher, and there is no sign that this work made the callback slower. The other changes also differed from run to run in both versions. Where every effect chain runs twice the work is still twice: in the full run, `warm` had 274 late callbacks and a steady project with twice the tracks had 354. Heavy projects can still drop out during a preparation; this is not solved.

## Test results on record (second instances for a new order, 2026-12-29)

Run on the uncommitted working tree of the local branch `seamless-reorder`, from `main` at `bee867f`, on a Linux x86_64 virtual machine with 2 CPUs; Windows programs under Wine 9 (cross-built with rustc 1.91.1). **No run on real Windows or macOS, no audio or MIDI hardware, no third-party plug-in; nobody has listened.**

| Run | Result |
|---|---|
| `cargo fmt --all -- --check`, `cargo clippy --workspace --all-targets --locked -- -D warnings` | exit 0 |
| `xvfb-run -a cargo test --workspace --release --locked --no-fail-fast` | exit 0; 3392 passed, 0 failed, 5 ignored |
| the same without `--release`, with `CARGO_PROFILE_DEV_DEBUG=0 CARGO_INCREMENTAL=0` | exit 0; 3392 passed, 0 failed, 5 ignored |
| `cargo build --workspace --release --locked` | exit 0 |
| `cargo check -p yamaar-window -p yamaar-audio-io -p yamaar-midi-io --features check-foreign-backends --locked` | exit 0; type check only |
| `cargo-1.91 check --workspace --all-targets --locked -Zbuild-std` for `aarch64-apple-darwin` and `x86_64-apple-darwin` | exit 0; type check only |
| `cargo-1.91 build --workspace --release --locked` for `x86_64-pc-windows-gnu` | exit 0; cross-build |
| `cargo-1.91 test --workspace --release --locked --no-fail-fast --lib --bins --tests` for that target, under Wine 9 | exit 0; 3260 passed, 0 failed, 4 ignored; not native Windows |
| `insert_reorder_warning` with a PulseAudio null sink, three times | passed; the change-over was followed to "The new plug-in order is playing." |
| the engine's transition, lifecycle, state and long-session tests of `yamaar-tests`, repeated for 7 minutes (release) | 5 rounds, none failed |
| `yamaar-plugin-engine` `live_lifecycle` (real worker processes), repeated for 90 seconds | 21 rounds, none failed |

The stress runs are short repetitions, not a soak of hours. After the runs above, temporary diagnostic prints were removed from `insert_reorder_warning.rs` (a test file; no other file changed but this record). On that final code `fmt`, `clippy`, the whole Linux Release tests (3392 passed, 0 failed, 5 ignored), this test in Linux Debug, with the null sink and under Wine, both macOS type checks and the Windows cross-build were run again; the whole Debug and Wine suites and the stress repetitions were not. Without a sound device `insert_reorder_warning` does not follow the change-over to its end. In the earlier records below, the statement that a null-sink run showed the status "The new plug-in order is playing." did not prove playback: the program then set that status also when the song was not playing.

### What changed and how it was checked

* `hosted_transition.rs`: with second instances the output before the change-over equals the old order (difference 0), and after it is within 2e-7 of the new order having always been; six pairs of stand-ins (saturator, filter, echoes, reverbs, compressor), 11 materials, 44.1 and 96 kHz. Level during the change -0.64 / +0.02 dB against the two orders, largest step no more than the material's own. A further change or a return during the warm-up, a removal during it, Stop and Seek during it.
* `hosted_lifecycle.rs`: no heap use in the callback through warm-up, restart, change-over and Stop; a fader moved during a warm-up is heard at once (failed before the fix); keys and pedal let go during a warm-up do not hang.
* `live_lifecycle.rs` (real workers): the second instance has the running one's settings and takes later changes with it; a crashed instance is not doubled; when the second cannot be made the running one is kept and the user is told.
* `project_view.rs`: nothing is pending after a build on the calling thread (failed before the fix).

### Callback time

`callback_timing`, `LiveEngine::process` called directly, **no audio device**, `YAMAAR_TIMING_TRIALS=30 chrt -f 80 taskset -c 1`, release; 1, 4 and 8 tracks, 44.1, 48 and 96 kHz, 32 to 512 frames. `warm` is a new order with second instances (both renderers run; a tenth of the changes, over 4.25 s each). The stand-ins do no work. "Late" counts callbacks over the deadline by wall time / also by CPU time.

| change | worst repeatable CPU / deadline | worst CPU p99 / deadline | late during changes | late with no change |
|---|---|---|---|---|
| copy | 0.51 | 0.40 | 0 / 0 of 205290 | 3 / 1 |
| copy-all | 0.56 | 0.52 | 0 / 0 of 136860 | 2 / 0 |
| plugins | 0.41 | 0.36 | 4 / 2 of 205290 | 0 / 0 |
| remove | 0.41 | 0.39 | 2 / 0 of 205290 | 1 / 1 |
| replace | 0.49 | 0.39 | 3 / 2 of 205290 | 2 / 0 |
| bypass | 0.45 | 0.45 | 4 / 1 of 205290 | 2 / 1 |
| mixed | 0.38 | 0.37 | 0 / 0 of 205290 | 0 / 0 |
| warm | 0.77 | 0.79 | 56 / 51 of 435681 | 3 / 0 |

Late `warm` callbacks by CPU time: 39 at 8 tracks, 96 kHz, 32 frames; 10 at 8 tracks, 96 kHz, 256 frames; 2 at 4 tracks, 96 kHz, 64 frames. Running both orders roughly doubles the work for the warm-up; this is not solved.

## Test results on record (reorder architecture and warnings, 2026-12-29)

Run on the uncommitted working tree of the local branch `seamless-reorder`, from `main` at `bee867f`, on a Linux x86_64 virtual machine with 2 CPUs; Windows programs under Wine 9 (cross-built with rustc 1.91.1). **No run on real Windows or macOS, no audio or MIDI hardware, no third-party plug-in; nobody has listened.**

| Run | Result |
|---|---|
| `cargo fmt --all -- --check`, `cargo clippy --workspace --all-targets --locked -- -D warnings` | exit 0 |
| `xvfb-run -a cargo test --workspace --release --locked --no-fail-fast` | exit 0; 3382 passed, 0 failed, 5 ignored |
| the same without `--release`, with `CARGO_PROFILE_DEV_DEBUG=0 CARGO_INCREMENTAL=0` | exit 0; 3382 passed, 0 failed, 5 ignored |
| `cargo build --workspace --release --locked` | exit 0 |
| `cargo check -p yamaar-window -p yamaar-audio-io -p yamaar-midi-io --features check-foreign-backends --locked` | exit 0; type check only |
| `cargo-1.91 check --workspace --all-targets --locked -Zbuild-std` for `aarch64-apple-darwin` and `x86_64-apple-darwin` | exit 0; type check only |
| `cargo-1.91 build --workspace --release --locked` for `x86_64-pc-windows-gnu` | exit 0; cross-build |
| `cargo-1.91 test --workspace --release --locked --no-fail-fast --lib --bins --tests` for that target, under Wine 9 | exit 0; 3250 passed, 0 failed, 4 ignored; not native Windows |
| the engine's transition, lifecycle, state and long-session tests of `yamaar-tests`, repeated for 7 minutes (release) | 7 rounds, none failed |
| `yamaar-plugin-engine` `live_lifecycle` (real worker processes), repeated for 1 minute | 17 rounds, none failed |

The stress runs are short repetitions, not a soak of hours.

After the Debug, Wine and stress runs, one status-line wording in `yamaar-app/src/gui/studio_shell/engine_drive.rs` was changed (no claim that the new order plays when playback was stopped meanwhile). On that final code `fmt`, `clippy`, the whole Linux Release tests (3382 passed, 0 failed, 5 ignored), both macOS type checks and the Windows cross-build were run again; Debug, Wine and the stress repetitions were not.

### What is new in the tests

* `hosted_transition.rs`: reverb and compressor, two echoes, two reverbs, compressor and saturator changing places equal the same instances swapped by hand to the sample from 3 ms on; a reorder at every block, forty times; automation following a plug-in to its new place; a reorder beside another edit equals the reorder alone (fails without the change: 0.24 apart); the settled generation.
* `hosted_lifecycle.rs`: CC120 and CC123 on all 16 channels (failed before the fix); no heap use in the callback for a compound edit.
* `live_lifecycle.rs`: a plug-in in this process is not run or cleared by the callback after its tail closed, until the control thread has cleared it.
* `insert_reorder_warning.rs`: the question, Cancel, OK and the final status through the real shell and worker processes. Its last step is checked strictly only with a sound device (run once with a PulseAudio null sink: the status reached "The new plug-in order is playing.").

### Reorder measurements

| | Before | Now |
|---|---|---|
| Saturator and filter: lowest / highest 2.5 ms level | -1.7 / +1.2 dB | the same |
| Echo and saturator | -5.2 / +4.2 dB | the same |
| Largest step in those two pairs, times the material's own | 2.1 | 2.1 |
| Reorder of hosted plug-ins in one edit with another change, against the reorder alone | predicted audio (0.24 apart, 44.1 kHz kick) | identical |

Against "the new order had always been" (stand-ins, 11 materials, four rates): compressor and saturator within -40 dB after 3 to 53 ms; reverb and compressor after 193 to 673 ms; two echoes 653 to 783 ms where reached (17 of 44 not within 1 s); two reverbs 533 to 633 ms (39 of 43 not within 1 s). Largest step 8 times the material's own (reverb and compressor, bass, 96 kHz), the same as the bare instances swapped by hand. Latency added: none. These are limits of one instance, not solved.

### Callback times (measured)

`callback_timing.rs`, `YAMAAR_TIMING_TRIALS=30`, `chrt -f 80 taskset -c 1`, stand-in plug-ins that pass the sound on. Microseconds; each row is the worst of seven kinds of change (each made and undone in turn; `mixed` is new).

| tracks | rate | buffer | deadline µs | wall avg / p95 / p99 / max | CPU avg / p95 / p99 / max | late of callbacks: wall / CPU |
|---|---|---|---|---|---|---|
| 1 | 44100 | 32 | 726 | 9 / 20 / 32 / 105 | 10 / 21 / 33 / 69 | 0 / 0 of 49680 |
| 1 | 44100 | 64 | 1451 | 18 / 36 / 51 / 93 | 18 / 37 / 52 / 96 | 0 / 0 of 24840 |
| 1 | 44100 | 128 | 2902 | 34 / 59 / 81 / 128 | 35 / 60 / 82 / 132 | 0 / 0 of 12420 |
| 1 | 44100 | 256 | 5805 | 69 / 121 / 169 / 230 | 69 / 122 / 170 / 231 | 0 / 0 of 6300 |
| 1 | 44100 | 512 | 11610 | 137 / 238 / 279 / 342 | 138 / 240 / 281 / 346 | 0 / 0 of 3240 |
| 1 | 48000 | 32 | 667 | 10 / 20 / 34 / 648 | 10 / 22 / 34 / 95 | 0 / 0 of 54000 |
| 1 | 48000 | 64 | 1333 | 18 / 37 / 54 / 105 | 19 / 37 / 54 / 105 | 0 / 0 of 27000 |
| 1 | 48000 | 128 | 2667 | 35 / 62 / 90 / 194 | 36 / 63 / 91 / 162 | 0 / 0 of 13500 |
| 1 | 48000 | 256 | 5333 | 70 / 130 / 160 / 186 | 71 / 131 / 161 / 188 | 0 / 0 of 6840 |
| 1 | 48000 | 512 | 10667 | 137 / 249 / 292 / 317 | 137 / 251 / 294 / 319 | 0 / 0 of 3420 |
| 1 | 96000 | 32 | 333 | 10 / 20 / 33 / 190 | 10 / 20 / 34 / 163 | 0 / 0 of 108000 |
| 1 | 96000 | 64 | 667 | 18 / 36 / 54 / 106 | 19 / 36 / 54 / 106 | 0 / 0 of 54000 |
| 1 | 96000 | 128 | 1333 | 36 / 65 / 95 / 146 | 36 / 66 / 96 / 150 | 0 / 0 of 27000 |
| 1 | 96000 | 256 | 2667 | 70 / 135 / 174 / 210 | 71 / 136 / 175 / 210 | 0 / 0 of 13500 |
| 1 | 96000 | 512 | 5333 | 139 / 273 / 302 / 330 | 139 / 275 / 304 / 345 | 0 / 0 of 6840 |
| 4 | 44100 | 32 | 726 | 40 / 67 / 92 / 166 | 40 / 68 / 92 / 166 | 0 / 0 of 57960 |
| 4 | 44100 | 64 | 1451 | 73 / 109 / 146 / 354 | 74 / 110 / 147 / 243 | 0 / 0 of 28980 |
| 4 | 44100 | 128 | 2902 | 143 / 204 / 287 / 367 | 144 / 205 / 287 / 368 | 0 / 0 of 14490 |
| 4 | 44100 | 256 | 5805 | 282 / 369 / 532 / 579 | 283 / 371 / 533 / 580 | 0 / 0 of 7350 |
| 4 | 44100 | 512 | 11610 | 553 / 782 / 892 / 1062 | 554 / 784 / 893 / 1064 | 0 / 0 of 3780 |
| 4 | 48000 | 32 | 667 | 39 / 65 / 88 / 145 | 39 / 65 / 89 / 140 | 0 / 0 of 63000 |
| 4 | 48000 | 64 | 1333 | 79 / 127 / 165 / 264 | 80 / 128 / 166 / 265 | 0 / 0 of 31500 |
| 4 | 48000 | 128 | 2667 | 149 / 219 / 288 / 360 | 149 / 221 / 288 / 361 | 0 / 0 of 15750 |
| 4 | 48000 | 256 | 5333 | 284 / 379 / 595 / 680 | 285 / 380 / 596 / 683 | 0 / 0 of 7980 |
| 4 | 48000 | 512 | 10667 | 557 / 758 / 829 / 882 | 558 / 759 / 830 / 884 | 0 / 0 of 3990 |
| 4 | 96000 | 32 | 333 | 43 / 71 / 95 / 198 | 44 / 71 / 96 / 199 | 0 / 0 of 126000 |
| 4 | 96000 | 64 | 667 | 79 / 114 / 152 / 263 | 80 / 115 / 153 / 223 | 0 / 0 of 63000 |
| 4 | 96000 | 128 | 1333 | 155 / 213 / 290 / 1409 | 155 / 214 / 290 / 387 | 1 / 0 of 31500 |
| 4 | 96000 | 256 | 2667 | 311 / 389 / 548 / 50590 | 289 / 390 / 544 / 624 | 1 / 0 of 15750 |
| 4 | 96000 | 512 | 5333 | 553 / 702 / 1044 / 1215 | 554 / 704 / 1045 / 1216 | 0 / 0 of 7980 |
| 8 | 44100 | 32 | 726 | 90 / 132 / 170 / 266 | 91 / 133 / 169 / 258 | 0 / 0 of 57960 |
| 8 | 44100 | 64 | 1451 | 165 / 234 / 313 / 1433 | 166 / 236 / 314 / 421 | 0 / 0 of 28980 |
| 8 | 44100 | 128 | 2902 | 338 / 456 / 594 / 864 | 339 / 457 / 595 / 865 | 0 / 0 of 14490 |
| 8 | 44100 | 256 | 5805 | 586 / 652 / 1034 / 1070 | 587 / 654 / 1035 / 1071 | 0 / 0 of 7350 |
| 8 | 44100 | 512 | 11610 | 1112 / 1484 / 1576 / 51241 | 1114 / 1486 / 1577 / 1742 | 2 / 0 of 3780 |
| 8 | 48000 | 32 | 667 | 88 / 128 / 169 / 50288 | 89 / 128 / 169 / 230 | 1 / 0 of 63000 |
| 8 | 48000 | 64 | 1333 | 166 / 211 / 311 / 390 | 167 / 211 / 311 / 390 | 0 / 0 of 31500 |
| 8 | 48000 | 128 | 2667 | 324 / 388 / 593 / 50580 | 325 / 389 / 594 / 692 | 1 / 0 of 15750 |
| 8 | 48000 | 256 | 5333 | 598 / 670 / 1054 / 1109 | 600 / 672 / 1055 / 1110 | 0 / 0 of 7980 |
| 8 | 48000 | 512 | 10667 | 1139 / 1437 / 1557 / 47176 | 1141 / 1439 / 1558 / 1641 | 1 / 0 of 3990 |
| 8 | 96000 | 32 | 333 | 92 / 131 / 167 / 844 | 93 / 131 / 168 / 407 | 4 / 1 of 126000 |
| 8 | 96000 | 64 | 667 | 173 / 211 / 315 / 50380 | 171 / 212 / 316 / 405 | 5 / 0 of 63000 |
| 8 | 96000 | 128 | 1333 | 349 / 391 / 621 / 50556 | 339 / 392 / 618 / 1159 | 4 / 0 of 31500 |
| 8 | 96000 | 256 | 2667 | 622 / 667 / 1102 / 50827 | 600 / 669 / 1101 / 1193 | 5 / 0 of 15750 |
| 8 | 96000 | 512 | 5333 | 1212 / 1301 / 2008 / 51254 | 1169 / 1300 / 2003 / 2247 | 4 / 0 of 7980 |

In all: 29 of 1,368,600 callbacks with a change were late by wall time, 1 of them also by CPU time (8 tracks, 96 kHz, 32 frames: 407 µs against 333). Steady callbacks: 28 late. A control loop with no engine: 30 late, the longest 51 ms. So the machine interrupts for that long by itself; this does not show that it caused every late callback. The largest repeatable CPU time was 0.54 of the deadline. Figures are not comparable row by row with earlier campaigns (other set of changes).

## Test results on record (hosted plug-in lifecycle stabilization, 2026-12-29)

Run on the uncommitted working tree of the local branch `seamless-reorder`, from `main` at `bee867f`, on a Linux x86_64 virtual machine with 2 CPUs; Windows programs under Wine 9 (cross-built with rustc 1.91.1). **No run on real Windows or macOS, no audio or MIDI hardware, no third-party plug-in; nobody has listened.**

| Run | Result |
|---|---|
| `xvfb-run -a cargo test --workspace --release --locked --no-fail-fast` | exit 0; 3368 passed, 0 failed, 5 ignored |
| the same without `--release`, with `CARGO_PROFILE_DEV_DEBUG=0 CARGO_INCREMENTAL=0` | exit 0; 3368 passed, 0 failed, 5 ignored |
| `cargo fmt --all -- --check`, `cargo clippy --workspace --all-targets --locked -- -D warnings` | exit 0 |
| `cargo build --workspace --release --locked` | exit 0 |
| `cargo check -p yamaar-window -p yamaar-audio-io -p yamaar-midi-io --features check-foreign-backends --locked` | exit 0; type check only |
| `cargo-1.91 check --workspace --all-targets --locked -Zbuild-std` for `aarch64-apple-darwin` and `x86_64-apple-darwin` | exit 0; type check only |
| `cargo-1.91 build --workspace --release --locked` for `x86_64-pc-windows-gnu` | exit 0; cross-build |
| `cargo-1.91 test --workspace --release --locked --no-fail-fast --lib --bins --tests` for that target, under Wine 9 | exit 0; 3236 passed, 0 failed, 4 ignored; not native Windows |

### What is tested, added to the section below

* `hosted_transition.rs`: a reorder against the same swap made by hand on the bare instances (level within 2 dB, step within 0.3); a removal and a replacement against the intended sound (the instance's own tail plus the replacement behind a 10 ms fade), below 1e-4; reorder of plug-ins behind a worker-like pipeline. 11 synthetic materials (now also impulse, sine and noise) at 44.1, 48, 88.2 and 96 kHz.
* `hosted_lifecycle.rs`: sustain, sostenuto and pitch wheel on all 16 channels when an instrument goes; undo after the player let go; after a stop; 24 echoes removed at once; another sample rate; an effect added while playing; an undo does not replay closed audio.
* `live_lifecycle.rs`: a worker that dies during an edit does not hold up the audio (Linux, test plug-in).

### Transition quality: this campaign

| | Start of campaign | Now |
|---|---|---|
| Saturator and filter change places: lowest 2.5 ms level | -4.2 dB | -1.7 dB (highest +1.2) |
| Echo and saturator change places: lowest / highest | -5.2 / +4.2 dB | -5.2 / +4.2 dB, as the bare instances do |
| Largest sample step, times the material's own | 2.1 | 2.1 |
| Removal and replacement against the intended sound | not measured | 0.0000000 (the engine's sound was not changed; the earlier -23 to -38 dB compared with an instant cut) |
| Effect added while playing, then removed | cut after 10 ms | rings out |
| Undo after a closed tail | played old audio (peak 0.27) | silent |
| Pitch wheel of a removed instrument | stayed bent | put back |

### Callback times (measured)

`callback_timing`, `LiveEngine::process` called directly, **no audio device**, `YAMAAR_TIMING_TRIALS=50 chrt -f 80 taskset -c 1`, release. Changes: `copy`, `copy-all` (built-in order), `plugins` (two stand-ins change places), `remove`, `replace`, `bypass` (two stand-ins on every track). The stand-ins do no work. Each figure is the worst over these changes, in microseconds, of the callbacks around a change.

| tracks | rate | buffer | deadline µs | wall avg / p95 / p99 / max | CPU avg / p95 / p99 / max | late: wall / CPU |
|---|---|---|---|---|---|---|
| 1 | 44100 | 32 | 726 | 9 / 16 / 31 / 88 | 10 / 18 / 32 / 98 | 0 / 0 |
| 1 | 44100 | 128 | 2902 | 33 / 54 / 74 / 116 | 34 / 54 / 75 / 118 | 0 / 0 |
| 1 | 44100 | 512 | 11610 | 131 / 209 / 242 / 263 | 131 / 210 / 244 / 264 | 0 / 0 |
| 1 | 48000 | 32 | 667 | 9 / 17 / 31 / 68 | 10 / 18 / 31 / 69 | 0 / 0 |
| 1 | 48000 | 128 | 2667 | 34 / 54 / 78 / 173 | 34 / 55 / 79 / 244 | 0 / 0 |
| 1 | 48000 | 512 | 10667 | 132 / 216 / 249 / 295 | 132 / 216 / 250 / 296 | 0 / 0 |
| 1 | 96000 | 32 | 333 | 9 / 16 / 30 / 319 | 10 / 17 / 30 / 323 | 0 / 0 |
| 1 | 96000 | 128 | 1333 | 35 / 60 / 87 / 241 | 35 / 60 / 87 / 174 | 0 / 0 |
| 1 | 96000 | 512 | 5333 | 133 / 233 / 305 / 363 | 134 / 235 / 306 / 365 | 0 / 0 |
| 4 | 44100 | 32 | 726 | 36 / 59 / 77 / 194 | 37 / 59 / 78 / 175 | 0 / 0 |
| 4 | 44100 | 128 | 2902 | 137 / 189 / 260 / 49448 | 136 / 189 / 261 / 372 | 1 / 0 |
| 4 | 44100 | 512 | 11610 | 523 / 739 / 792 / 828 | 524 / 740 / 793 / 829 | 0 / 0 |
| 4 | 48000 | 32 | 667 | 37 / 61 / 79 / 203 | 37 / 61 / 79 / 163 | 0 / 0 |
| 4 | 48000 | 128 | 2667 | 136 / 187 / 260 / 338 | 136 / 188 / 261 / 339 | 0 / 0 |
| 4 | 48000 | 512 | 10667 | 531 / 672 / 821 / 897 | 532 / 673 / 822 / 899 | 0 / 0 |
| 4 | 96000 | 32 | 333 | 40 / 64 / 87 / 171 | 40 / 65 / 88 / 172 | 0 / 0 |
| 4 | 96000 | 128 | 1333 | 145 / 198 / 273 / 388 | 145 / 199 / 274 / 388 | 0 / 0 |
| 4 | 96000 | 512 | 5333 | 539 / 671 / 1059 / 1149 | 540 / 672 / 1061 / 1141 | 0 / 0 |
| 8 | 44100 | 32 | 726 | 82 / 119 / 147 / 253 | 83 / 119 / 147 / 256 | 0 / 0 |
| 8 | 44100 | 128 | 2902 | 308 / 359 / 552 / 626 | 309 / 360 / 552 / 627 | 0 / 0 |
| 8 | 44100 | 512 | 11610 | 1095 / 1467 / 1535 / 50280 | 1096 / 1468 / 1536 / 1613 | 1 / 0 |
| 8 | 48000 | 32 | 667 | 84 / 121 / 157 / 283 | 85 / 122 / 158 / 276 | 0 / 0 |
| 8 | 48000 | 128 | 2667 | 300 / 356 / 575 / 958 | 300 / 356 / 576 / 958 | 0 / 0 |
| 8 | 48000 | 512 | 10667 | 1097 / 1439 / 1517 / 1580 | 1099 / 1441 / 1519 / 1581 | 0 / 0 |
| 8 | 96000 | 32 | 333 | 89 / 127 / 162 / 1287 | 89 / 128 / 161 / 314 | 1 / 0 |
| 8 | 96000 | 128 | 1333 | 337 / 366 / 581 / 50430 | 324 / 367 / 580 / 675 | 2 / 0 |
| 8 | 96000 | 512 | 5333 | 1097 / 1160 / 1928 / 51028 | 1098 / 1162 / 1930 / 2077 | 3 / 0 |

Of 1,313,250 callbacks around a change, 8 took longer than the deadline by wall time and none by CPU time; 13 steady callbacks were late, and the control loop with no engine was late 10 times (worst 50,962 µs). The late ones are taken to be the virtual machine holding the thread. Zero deadline misses on real hardware is not claimed. The smallest margin was one track at 96 kHz and 32 frames around a bypass: 323 µs of CPU for 333.

## Test results on record (hosted plug-in transitions and tails, 2026-12-29)

Run on the uncommitted working tree of the local branch `seamless-reorder`, from `main` at `bee867f`, on a Linux x86_64 virtual machine with 2 CPUs; Windows programs under Wine 9 (cross-built with rustc 1.91.1). **No run on real Windows or macOS, no audio or MIDI hardware, no third-party plug-in; nobody has listened.**

| Run | Result |
|---|---|
| `xvfb-run -a cargo test --workspace --release --locked --no-fail-fast` | exit 0; 3357 passed, 0 failed, 5 ignored |
| the same without `--release`, with `CARGO_PROFILE_DEV_DEBUG=0 CARGO_INCREMENTAL=0` | exit 0; 3357 passed, 0 failed, 5 ignored |
| `cargo fmt --all -- --check`, `cargo clippy --workspace --all-targets --locked -- -D warnings` | exit 0 |
| `cargo build --workspace --release --locked` | exit 0 |
| `cargo check -p yamaar-window -p yamaar-audio-io -p yamaar-midi-io --features check-foreign-backends --locked` | exit 0; type check only |
| `cargo-1.91 check --workspace --all-targets --locked -Zbuild-std` for `aarch64-apple-darwin` and `x86_64-apple-darwin` | exit 0; type check only |
| `cargo-1.91 build --workspace --release --locked` for `x86_64-pc-windows-gnu` | exit 0; cross-build |
| `cargo-1.91 test --workspace --release --locked --no-fail-fast --lib --bins --tests` for that target, under Wine 9 | exit 0; 3225 passed, 0 failed, 4 ignored; not native Windows |

An earlier attempt at the Debug run stopped because the disk was full (linker errors); it was run again after the build cache was cleared.

### What is tested

* `hosted_transition.rs` (new): two stand-in plug-ins change places; an echo is removed, bypassed or replaced while it rings. 8 synthetic materials at 44.1, 48, 88.2 and 96 kHz; limits asserted are the measured values plus a margin.
* `hosted_lifecycle.rs` (new): removed and bypassed echo rings out and is then not run; no new input to a bypassed one; undo; a drone and a lossless echo are ended; latency; removed and replaced instruments let go of note and pedal; 500 edits in a row; a stop. A counting allocator sees no allocation or free in the callback.
* `live_lifecycle.rs`: an instance taken out of the project is kept while a renderer holds it, is the same one after an undo, and its worker ends once it is released (Linux, test plug-in).

### Transition quality (measured)

Engine level, stand-in effects. "Before" is the working tree at the start of this campaign (linear-prediction splice; hosted tails cut).

| | Before | After |
|---|---|---|
| Two plug-ins change places: largest sample step, times the material's own | 81 | 2.1 |
| the same: lowest 2.5 ms level against the quieter order | -8.2 dB | -5.2 dB |
| the same: highest against the louder order | +4.2 dB | +4.2 dB |
| Echo removed or bypassed: its tail, against the ideal | not heard | 0.0 to +0.2 dB |
| the same: difference to "signal + tail" | -8 to -14 dB | -23.7 to -40.7 dB |
| Echo replaced by another: difference to the ideal | not measured | -23.1 to -38.4 dB |

The level figures of a change of order remain because the change is made at one instant and an echo holds what it was given in the old order.

### Callback times (measured)

`callback_timing`, microseconds, repeatable worst around a change of two pass-through plug-ins, `chrt -f 80 taskset -c 1`, 60 changes, the start-of-campaign tree and this one run in turn on the same machine (two runs each). No audio device.

| tracks, rate, buffer | before | after |
|---|---|---|
| 1, 44100, 512 | 589, 591 | 142, 146 |
| 1, 48000, 64 | 321, 323 | 22, 23 |
| 8, 44100, 32 | 307, 292 | 85, 93 |
| 8, 44100, 512 | 1439, 1404 | 940, 947 |
| 8, 96000, 32 | 234, 231 | 129, 123 |

Steady playback was the same in both. Single callbacks were late now and then in both, and in the control loop with no engine; zero deadline misses is not claimed. The stand-ins do no work: the time of real plug-ins that ring out beside the chain comes on top and was not measured.

## Test results on record (engine stabilization campaign: effect state, tails, undo, 2026-12-29)

Run on the uncommitted working tree of the local branch `seamless-reorder`, from `main` at `bee867f`, on a Linux x86_64 virtual machine with 2 CPUs; Windows programs under Wine 9 (cross-built with rustc 1.91.1). **No run on real Windows or macOS, no audio or MIDI hardware, no third-party plug-in; nobody has listened.**

| Run | Result |
|---|---|
| `xvfb-run -a cargo test --workspace --release --locked --no-fail-fast` | exit 0; 3346 passed, 0 failed, 5 ignored |
| the same without `--release`, with `CARGO_PROFILE_DEV_DEBUG=0 CARGO_INCREMENTAL=0` | exit 0; 3346 passed, 0 failed, 5 ignored |
| `cargo fmt --all -- --check`, `cargo clippy --workspace --all-targets --locked -- -D warnings` | exit 0 |
| `cargo build --workspace --release --locked` | exit 0 |
| `cargo check -p yamaar-window -p yamaar-audio-io -p yamaar-midi-io --features check-foreign-backends --locked` | exit 0; type check only |
| `cargo-1.91 check --workspace --all-targets --locked -Zbuild-std` for `aarch64-apple-darwin` and `x86_64-apple-darwin` | exit 0; type check only |
| `cargo-1.91 build --workspace --release --locked` for `x86_64-pc-windows-gnu` | exit 0; cross-build |
| `cargo-1.91 test --workspace --release --locked --no-fail-fast --lib --bins --tests` for that target, under Wine 9 | exit 0; 3214 passed, 0 failed, 4 ignored; not native Windows |
| `gesture_undo` alone, 50 runs under Wine 9 | 0 failed |

**One earlier expectation was replaced.** `a_ringing_delay_through_changes_of_order_bypass_replacement_and_settings` (`order_and_release.rs`, itself new in this uncommitted tree) asserted that after switching a delay's bypass off again nothing old comes back. The specification now asks for the tail to be kept, so the test asserts the opposite: the echoes are those of a delay that was never bypassed. Tests that exist on `main` were not changed in meaning. In `fork_state.rs` (new) the copy budget was raised from 64 to 256 frames while the test was being written: a budget equal to the audio rate can never catch up.

### Effect state and MIDI: what is tested

* `fork_state.rs`: all 15 built-in effects continue bit for bit after their state is copied in parts (44.1 and 96 kHz).
* `built_in_state.rs`: echoes identical after repeated reorders (1 and 8 tracks) and bypass toggles; Stop, Pause, Seek during copying; 120 rapid setting changes with reorders make no step over 1.5 times the music's own.
* `order_and_release.rs`: removed delay rings out and returns; plug-in and built-in change places without the splice; keys, pedals and wheel let go during copying leave nothing held; disarm, "all off", reload, stop, seek, loop.
* MIDI thru: notes, CC64, CC66 and pitch bend released on all 16 channels (`device_host.rs`); device unplug (`yamaar-midi-io`); MIDI output (`midi_out/tests.rs`). Real devices: not tested.
* `long_session.rs`: 4 engines at 44.1/48/96 kHz, 640 edits each with transport moves; memory after 640 edits within 90 KB of that after 160.

### Windows/Wine undo failure: investigated and fixed

* One undo step of the test project is 36,928 bytes; 32 MiB holds exactly 908, the number seen. So the budget was at its floor.
* Wine reported the free memory correctly in a single call (7,611 MiB; Linux `MemAvailable` 7,610 MiB), also with 6 GiB of page cache.
* Four threads asking at once: in 98 of 100 runs at least one was told **0 MiB**. With the calls made one at a time: 0 of 100. Wine keeps the answer for a second and hands a concurrent caller the not yet filled copy (the explanation of the mechanism is our reading; the zeros are measured).
* Fix: `capacity_sys.rs` asks one call at a time and treats 0 as "unknown". The new test `threads_that_ask_at_once...` failed 87 of 100 times under Wine without the lock and 0 of 100 with it. The 1000-step expectation is unchanged.

### Callback times (measured)

`callback_timing`, microseconds, `LiveEngine::process` called directly, **no audio device**. Change kinds: `copy` (one track's built-in order changes), `copy-all` (all tracks), `plugins` (two pass-through stand-ins for hosted plug-ins change places: the splice). Run with `YAMAAR_TIMING_TRIALS=60 chrt -f 80 taskset -c 1`. Plug-in latency changes are not part of this measurement.

| | Release | Debug |
|---|---|---|
| largest repeatable CPU worst / deadline | 0.55 | 0.61 |
| callbacks late by CPU time, steady / around a change (all rows summed) | 98 / 52 | 9 / 31 |
| control (no engine): worst wall time, late callbacks | 52818 µs, 22 | 50804 µs, 30 |

No page fault was counted in any change callback. Late callbacks remain, also with no edit at all, so **zero deadline misses is not claimed**. The Debug run's count around a change came mostly from the 8-track 96 kHz 32-frame `copy-all` row (22); three repeats of that row gave 1 to 3.

Release, all 40 rate and buffer combinations, 1 and 8 tracks:

```
tracks rate buffer deadline change | steady: wall p50 p99 max, CPU p99 | change: worst wall per change p50 p99 max | repeatable CPU worst (at block) | late by wall/by CPU: steady, change | page faults per change, most in a callback | late change callbacks interrupted
1 44100 32 726 copy | 6 25 318, 25 | 44 67 79 | 17 (23) | 0/0, 0/0 of 16560 | 0, 0 | 0
1 44100 32 726 plugins | 6 23 42, 23 | 145 178 181 | 141 (0) | 0/0, 0/0 of 16560 | 0, 0 | 0
1 44100 64 1451 copy | 11 30 82, 30 | 55 138 226 | 34 (11) | 0/0, 0/0 of 8280 | 0, 0 | 0
1 44100 64 1451 plugins | 12 31 140, 32 | 290 329 348 | 292 (0) | 0/0, 0/0 of 8280 | 0, 0 | 0
1 44100 128 2902 copy | 22 45 72, 46 | 82 113 115 | 63 (5) | 0/0, 0/0 of 4140 | 0, 0 | 0
1 44100 128 2902 plugins | 23 50 185, 51 | 415 460 463 | 417 (0) | 0/0, 0/0 of 4140 | 0, 0 | 0
1 44100 256 5805 copy | 45 77 104, 77 | 130 189 198 | 130 (2) | 0/0, 0/0 of 2100 | 0, 0 | 0
1 44100 256 5805 plugins | 45 76 94, 76 | 445 485 495 | 446 (0) | 0/0, 0/0 of 2100 | 0, 0 | 0
1 44100 512 11610 copy | 105 133 157, 134 | 200 258 330 | 194 (0) | 0/0, 0/0 of 1080 | 0, 0 | 0
1 44100 512 11610 plugins | 106 130 163, 131 | 484 528 528 | 485 (0) | 0/0, 0/0 of 1080 | 0, 0 | 0
1 48000 32 667 copy | 6 25 46, 25 | 50 80 129 | 19 (0) | 0/0, 0/0 of 18000 | 0, 0 | 0
1 48000 32 667 plugins | 6 25 49, 25 | 151 191 201 | 144 (0) | 0/0, 0/0 of 18000 | 0, 0 | 0
1 48000 64 1333 copy | 12 31 86, 31 | 63 94 234 | 34 (12) | 0/0, 0/0 of 9000 | 0, 0 | 0
1 48000 64 1333 plugins | 12 31 94, 32 | 283 330 337 | 285 (0) | 0/0, 0/0 of 9000 | 0, 0 | 0
1 48000 128 2667 copy | 23 47 146, 47 | 88 129 140 | 62 (6) | 0/0, 0/0 of 4500 | 0, 0 | 0
1 48000 128 2667 plugins | 23 46 58, 47 | 420 499 518 | 412 (0) | 0/0, 0/0 of 4500 | 0, 0 | 0
1 48000 256 5333 copy | 45 77 100, 77 | 121 171 179 | 106 (0) | 0/0, 0/0 of 2280 | 0, 0 | 0
1 48000 256 5333 plugins | 46 80 137, 80 | 436 497 705 | 438 (0) | 0/0, 0/0 of 2280 | 0, 0 | 0
1 48000 512 10667 copy | 104 129 137, 129 | 224 288 307 | 209 (1) | 0/0, 0/0 of 1140 | 0, 0 | 0
1 48000 512 10667 plugins | 106 131 219, 132 | 497 565 567 | 499 (0) | 0/0, 0/0 of 1140 | 0, 0 | 0
1 88200 32 363 copy | 6 24 45, 25 | 50 87 90 | 20 (46) | 0/0, 0/0 of 33120 | 0, 0 | 0
1 88200 32 363 plugins | 6 22 53, 23 | 93 134 147 | 80 (0) | 0/0, 0/0 of 33120 | 0, 0 | 0
1 88200 64 726 copy | 11 30 131, 30 | 63 107 126 | 31 (0) | 0/0, 0/0 of 16560 | 0, 0 | 0
1 88200 64 726 plugins | 12 30 70, 31 | 156 194 201 | 149 (0) | 0/0, 0/0 of 16560 | 0, 0 | 0
1 88200 128 1451 copy | 23 46 101, 46 | 84 120 147 | 58 (11) | 0/0, 0/0 of 8280 | 0, 0 | 0
1 88200 128 1451 plugins | 23 49 151, 49 | 302 365 420 | 304 (0) | 0/0, 0/0 of 8280 | 0, 0 | 0
1 88200 256 2902 copy | 45 82 286, 82 | 146 208 236 | 123 (5) | 0/0, 0/0 of 4140 | 0, 0 | 0
1 88200 256 2902 plugins | 47 88 151, 89 | 409 498 688 | 410 (0) | 0/0, 0/0 of 4140 | 0, 0 | 0
1 88200 512 5805 copy | 103 149 380, 145 | 294 359 417 | 296 (2) | 0/0, 0/0 of 2100 | 0, 0 | 0
1 88200 512 5805 plugins | 104 141 315, 140 | 465 512 514 | 467 (0) | 0/0, 0/0 of 2100 | 0, 0 | 0
1 96000 32 333 copy | 6 25 443, 25 | 58 131 875 | 23 (0) | 1/1, 1/1 of 36000 | 0, 0 | 0
1 96000 32 333 plugins | 6 25 289, 25 | 93 120 131 | 83 (0) | 0/0, 0/0 of 36000 | 0, 0 | 0
1 96000 64 667 copy | 12 31 116, 31 | 71 112 167 | 34 (0) | 0/0, 0/0 of 18000 | 0, 0 | 0
1 96000 64 667 plugins | 12 31 59, 32 | 165 215 234 | 155 (0) | 0/0, 0/0 of 18000 | 0, 0 | 0
1 96000 128 1333 copy | 23 48 72, 49 | 100 170 306 | 64 (12) | 0/0, 0/0 of 9000 | 0, 0 | 0
1 96000 128 1333 plugins | 23 47 132, 48 | 265 331 359 | 265 (0) | 0/0, 0/0 of 9000 | 0, 0 | 0
1 96000 256 2667 copy | 46 75 106, 76 | 150 188 189 | 132 (6) | 0/0, 0/0 of 4500 | 0, 0 | 0
1 96000 256 2667 plugins | 46 77 307, 77 | 407 463 467 | 409 (0) | 0/0, 0/0 of 4500 | 0, 0 | 0
1 96000 512 5333 copy | 98 121 138, 121 | 250 351 352 | 213 (0) | 0/0, 0/0 of 2280 | 0, 0 | 0
1 96000 512 5333 plugins | 105 129 180, 129 | 468 566 604 | 469 (0) | 0/0, 0/0 of 2280 | 0, 0 | 0
8 44100 32 726 copy | 46 85 243, 86 | 124 328 373 | 99 (0) | 0/0, 0/0 of 16560 | 0, 0 | 0
8 44100 32 726 copy-all | 45 82 328, 82 | 178 228 257 | 136 (237) | 0/0, 0/0 of 16560 | 0, 0 | 0
8 44100 32 726 plugins | 45 81 50180, 82 | 244 291 295 | 246 (0) | 1/0, 0/0 of 16560 | 0, 0 | 0
8 44100 64 1451 copy | 103 137 307, 138 | 189 326 503 | 165 (11) | 0/0, 0/0 of 8280 | 0, 0 | 0
8 44100 64 1451 copy-all | 103 137 412, 137 | 279 344 455 | 241 (120) | 0/0, 0/0 of 8280 | 0, 0 | 0
8 44100 64 1451 plugins | 99 139 403, 139 | 438 540 789 | 440 (0) | 0/0, 0/0 of 8280 | 0, 0 | 0
8 44100 128 2902 copy | 189 227 410, 228 | 320 425 496 | 278 (5) | 0/0, 0/0 of 4140 | 0, 0 | 0
8 44100 128 2902 copy-all | 189 233 501, 233 | 506 562 574 | 476 (65) | 0/0, 0/0 of 4140 | 0, 0 | 0
8 44100 128 2902 plugins | 190 283 465, 278 | 637 772 878 | 639 (0) | 0/0, 0/0 of 4140 | 0, 0 | 0
8 44100 256 5805 copy | 374 440 731, 432 | 601 668 946 | 598 (2) | 0/0, 0/0 of 2100 | 0, 0 | 0
8 44100 256 5805 copy-all | 381 669 1830, 664 | 846 1233 1284 | 824 (31) | 0/0, 0/0 of 2100 | 0, 0 | 0
8 44100 256 5805 plugins | 374 459 547, 460 | 826 952 982 | 830 (0) | 0/0, 0/0 of 2100 | 0, 0 | 0
8 44100 512 11610 copy | 751 808 1115, 808 | 977 1144 1154 | 972 (0) | 0/0, 0/0 of 1080 | 0, 0 | 0
8 44100 512 11610 copy-all | 756 1326 4676, 1327 | 1260 1379 1382 | 1204 (14) | 0/0, 0/0 of 1080 | 0, 0 | 0
8 44100 512 11610 plugins | 751 836 1438, 838 | 1222 1666 3732 | 1224 (0) | 0/0, 0/0 of 1080 | 0, 0 | 0
8 48000 32 667 copy | 45 83 309, 83 | 121 165 198 | 110 (0) | 0/0, 0/0 of 18000 | 0, 0 | 0
8 48000 32 667 copy-all | 45 80 346, 81 | 168 324 326 | 134 (259) | 0/0, 0/0 of 18000 | 0, 0 | 0
8 48000 32 667 plugins | 46 79 194, 80 | 231 302 360 | 226 (0) | 0/0, 0/0 of 18000 | 0, 0 | 0
8 48000 64 1333 copy | 97 139 345, 135 | 187 363 384 | 163 (0) | 0/0, 0/0 of 9000 | 0, 0 | 0
8 48000 64 1333 copy-all | 101 143 48000, 139 | 271 416 796 | 229 (138) | 1/0, 0/0 of 9000 | 0, 0 | 0
8 48000 64 1333 plugins | 99 146 502, 144 | 410 465 468 | 413 (0) | 0/0, 0/0 of 9000 | 0, 0 | 0
8 48000 128 2667 copy | 188 245 553, 241 | 313 398 455 | 295 (6) | 0/0, 0/0 of 4500 | 0, 0 | 0
8 48000 128 2667 copy-all | 187 237 628, 231 | 571 861 966 | 481 (66) | 0/0, 0/0 of 4500 | 0, 0 | 0
8 48000 128 2667 plugins | 188 247 395, 242 | 655 753 1470 | 647 (0) | 0/0, 0/0 of 4500 | 0, 0 | 0
8 48000 256 5333 copy | 364 440 737, 435 | 553 738 866 | 527 (0) | 0/0, 0/0 of 2280 | 0, 0 | 0
8 48000 256 5333 copy-all | 378 449 778, 446 | 871 1450 1529 | 824 (35) | 0/0, 0/0 of 2280 | 0, 0 | 0
8 48000 256 5333 plugins | 364 434 1012, 429 | 810 920 2509 | 811 (0) | 0/0, 0/0 of 2280 | 0, 0 | 0
8 48000 512 10667 copy | 748 846 1051, 848 | 985 1058 1329 | 985 (1) | 0/0, 0/0 of 1140 | 0, 0 | 0
8 48000 512 10667 copy-all | 742 832 1038, 828 | 1278 1443 1517 | 1201 (17) | 0/0, 0/0 of 1140 | 0, 0 | 0
8 48000 512 10667 plugins | 749 843 1120, 844 | 1228 1564 2136 | 1197 (0) | 0/0, 0/0 of 1140 | 0, 0 | 0
8 88200 32 363 copy | 48 96 829, 97 | 189 670 677 | 118 (0) | 78/78, 34/34 of 33120 | 0, 0 | 0
8 88200 32 363 copy-all | 48 96 828, 97 | 170 357 409 | 142 (470) | 1/1, 1/1 of 33120 | 0, 0 | 0
8 88200 32 363 plugins | 46 87 2532, 87 | 178 307 389 | 173 (0) | 3/3, 1/1 of 33120 | 0, 0 | 0
8 88200 64 726 copy | 101 140 1132, 140 | 196 350 942 | 173 (24) | 1/1, 1/1 of 16560 | 0, 2 | 0
8 88200 64 726 copy-all | 102 141 559, 141 | 305 430 446 | 252 (250) | 0/0, 0/0 of 16560 | 0, 0 | 0
8 88200 64 726 plugins | 101 147 337, 144 | 294 350 449 | 281 (0) | 0/0, 0/0 of 16560 | 0, 0 | 0
8 88200 128 1451 copy | 185 239 425, 231 | 330 424 497 | 293 (12) | 0/0, 0/0 of 8280 | 0, 0 | 0
8 88200 128 1451 copy-all | 187 249 507, 242 | 547 651 771 | 472 (120) | 0/0, 0/0 of 8280 | 0, 0 | 0
8 88200 128 1451 plugins | 186 246 3179, 246 | 517 889 1123 | 521 (0) | 2/2, 0/0 of 8280 | 0, 0 | 0
8 88200 256 2902 copy | 368 423 1080, 422 | 569 772 983 | 531 (5) | 0/0, 0/0 of 4140 | 0, 0 | 0
8 88200 256 2902 copy-all | 374 444 1361, 445 | 882 992 2847 | 818 (65) | 0/0, 0/0 of 4140 | 0, 0 | 0
8 88200 256 2902 plugins | 371 435 748, 435 | 812 869 876 | 815 (0) | 0/0, 0/0 of 4140 | 0, 0 | 0
8 88200 512 5805 copy | 735 797 1080, 797 | 1115 1298 1310 | 1112 (2) | 0/0, 0/0 of 2100 | 0, 0 | 0
8 88200 512 5805 copy-all | 742 1233 4816, 1234 | 1650 2114 2147 | 1557 (31) | 0/0, 0/0 of 2100 | 0, 0 | 0
8 88200 512 5805 plugins | 737 821 1264, 821 | 1193 1329 50950 | 1195 (0) | 0/0, 1/0 of 2100 | 0, 0 | 1
8 96000 32 333 copy | 47 87 1265, 88 | 143 1187 1321 | 106 (0) | 1/1, 5/2 of 36000 | 0, 0 | 0
8 96000 32 333 copy-all | 51 95 764, 95 | 195 394 452 | 154 (510) | 2/2, 4/4 of 36000 | 0, 0 | 0
8 96000 32 333 plugins | 47 86 703, 87 | 183 428 442 | 182 (0) | 2/2, 6/6 of 36000 | 0, 0 | 0
8 96000 64 667 copy | 101 134 2588, 135 | 198 483 716 | 169 (0) | 1/0, 1/1 of 18000 | 0, 0 | 0
8 96000 64 667 copy-all | 103 133 3952, 134 | 303 366 519 | 278 (274) | 2/2, 0/0 of 18000 | 0, 0 | 0
8 96000 64 667 plugins | 103 135 728, 135 | 293 700 1314 | 291 (0) | 1/1, 2/1 of 18000 | 0, 0 | 1
8 96000 128 1333 copy | 188 244 2101, 244 | 337 469 492 | 309 (13) | 2/2, 0/0 of 9000 | 0, 0 | 0
8 96000 128 1333 copy-all | 188 235 2204, 235 | 558 611 618 | 518 (138) | 1/1, 0/0 of 9000 | 0, 0 | 0
8 96000 128 1333 plugins | 190 246 4899, 246 | 496 657 816 | 498 (0) | 1/1, 0/0 of 9000 | 0, 0 | 0
8 96000 256 2667 copy | 374 422 908, 422 | 602 884 1262 | 581 (6) | 0/0, 0/0 of 4500 | 0, 0 | 0
8 96000 256 2667 copy-all | 375 468 928, 468 | 908 953 968 | 882 (66) | 0/0, 0/0 of 4500 | 0, 0 | 0
8 96000 256 2667 plugins | 374 433 893, 433 | 807 896 920 | 809 (0) | 0/0, 0/0 of 4500 | 0, 0 | 0
8 96000 512 5333 copy | 745 831 1119, 832 | 1043 1187 1333 | 1032 (3) | 0/0, 0/0 of 2280 | 0, 0 | 0
8 96000 512 5333 copy-all | 737 843 1269, 845 | 1693 1742 1772 | 1637 (35) | 0/0, 0/0 of 2280 | 0, 0 | 0
8 96000 512 5333 plugins | 745 808 986, 808 | 1210 1334 1371 | 1213 (0) | 0/0, 0/0 of 2280 | 0, 0 | 0
```

Debug:

```
tracks rate buffer deadline change | steady: wall p50 p99 max, CPU p99 | change: worst wall per change p50 p99 max | repeatable CPU worst (at block) | late by wall/by CPU: steady, change | page faults per change, most in a callback | late change callbacks interrupted
1 44100 32 726 copy | 6 26 279, 26 | 54 104 114 | 22 (0) | 0/0, 0/0 of 16560 | 0, 0 | 0
1 44100 32 726 plugins | 6 27 91, 27 | 213 268 272 | 209 (0) | 0/0, 0/0 of 16560 | 0, 0 | 0
1 44100 64 1451 copy | 12 39 129, 39 | 59 96 119 | 35 (11) | 0/0, 0/0 of 8280 | 0, 0 | 0
1 44100 64 1451 plugins | 12 33 304, 33 | 398 502 910 | 401 (0) | 0/0, 0/0 of 8280 | 0, 0 | 0
1 44100 128 2902 copy | 23 54 276, 55 | 87 164 169 | 68 (5) | 0/0, 0/0 of 4140 | 0, 0 | 0
1 44100 128 2902 plugins | 23 52 77, 49 | 566 623 623 | 568 (0) | 0/0, 0/0 of 4140 | 0, 0 | 0
1 44100 256 5805 copy | 47 97 216, 90 | 156 237 247 | 157 (2) | 0/0, 0/0 of 2100 | 0, 0 | 0
1 44100 256 5805 plugins | 48 85 206, 85 | 593 712 713 | 595 (0) | 0/0, 0/0 of 2100 | 0, 0 | 0
1 44100 512 11610 copy | 106 141 193, 141 | 215 308 439 | 207 (0) | 0/0, 0/0 of 1080 | 0, 0 | 0
1 44100 512 11610 plugins | 144 231 495, 229 | 1084 1331 1438 | 1086 (0) | 0/0, 0/0 of 1080 | 0, 0 | 0
1 48000 32 667 copy | 6 26 87, 26 | 49 75 91 | 20 (25) | 0/0, 0/0 of 18000 | 0, 0 | 0
1 48000 32 667 plugins | 6 26 77, 26 | 205 267 579 | 189 (0) | 0/0, 0/0 of 18000 | 0, 0 | 0
1 48000 64 1333 copy | 12 32 69, 32 | 70 146 154 | 35 (12) | 0/0, 0/0 of 9000 | 0, 0 | 0
1 48000 64 1333 plugins | 12 32 77, 33 | 368 420 436 | 366 (0) | 0/0, 0/0 of 9000 | 0, 0 | 0
1 48000 128 2667 copy | 23 49 97, 50 | 88 126 133 | 64 (6) | 0/0, 0/0 of 4500 | 0, 0 | 0
1 48000 128 2667 plugins | 24 51 172, 51 | 558 629 637 | 555 (0) | 0/0, 0/0 of 4500 | 0, 0 | 0
1 48000 256 5333 copy | 46 78 87, 78 | 121 163 183 | 105 (0) | 0/0, 0/0 of 2280 | 0, 0 | 0
1 48000 256 5333 plugins | 47 80 120, 80 | 585 651 676 | 588 (0) | 0/0, 0/0 of 2280 | 0, 0 | 0
1 48000 512 10667 copy | 106 131 144, 132 | 212 290 331 | 209 (1) | 0/0, 0/0 of 1140 | 0, 0 | 0
1 48000 512 10667 plugins | 107 150 354, 152 | 639 721 729 | 641 (0) | 0/0, 0/0 of 1140 | 0, 0 | 0
1 88200 32 363 copy | 6 25 372, 26 | 59 114 401 | 25 (0) | 1/0, 1/0 of 33120 | 0, 0 | 0
1 88200 32 363 plugins | 6 25 129, 26 | 129 194 333 | 115 (0) | 0/0, 0/0 of 33120 | 0, 0 | 0
1 88200 64 726 copy | 12 31 74, 32 | 63 100 104 | 32 (23) | 0/0, 0/0 of 16560 | 0, 0 | 0
1 88200 64 726 plugins | 12 36 235, 37 | 229 264 284 | 217 (0) | 0/0, 0/0 of 16560 | 0, 0 | 0
1 88200 128 1451 copy | 23 51 264, 51 | 96 148 229 | 63 (11) | 0/0, 0/0 of 8280 | 0, 0 | 0
1 88200 128 1451 plugins | 23 57 130, 58 | 395 462 474 | 397 (0) | 0/0, 0/0 of 8280 | 0, 0 | 0
1 88200 256 2902 copy | 46 78 102, 79 | 146 256 342 | 121 (5) | 0/0, 0/0 of 4140 | 0, 0 | 0
1 88200 256 2902 plugins | 46 81 244, 80 | 553 599 608 | 555 (0) | 0/0, 0/0 of 4140 | 0, 0 | 0
1 88200 512 5805 copy | 104 139 375, 139 | 287 382 387 | 283 (2) | 0/0, 0/0 of 2100 | 0, 0 | 0
1 88200 512 5805 plugins | 105 142 228, 142 | 617 672 680 | 619 (0) | 0/0, 0/0 of 2100 | 0, 0 | 0
1 96000 32 333 copy | 6 25 230, 26 | 53 89 90 | 26 (0) | 0/0, 0/0 of 36000 | 0, 0 | 0
1 96000 32 333 plugins | 6 25 180, 26 | 118 211 274 | 109 (0) | 0/0, 0/0 of 36000 | 0, 0 | 0
1 96000 64 667 copy | 12 32 93, 33 | 70 117 124 | 35 (0) | 0/0, 0/0 of 18000 | 0, 0 | 0
1 96000 64 667 plugins | 12 32 287, 32 | 196 250 253 | 195 (0) | 0/0, 0/0 of 18000 | 0, 0 | 0
1 96000 128 1333 copy | 23 49 82, 49 | 98 136 298 | 65 (12) | 0/0, 0/0 of 9000 | 0, 0 | 0
1 96000 128 1333 plugins | 24 50 74, 51 | 381 514 1334 | 377 (0) | 0/0, 1/1 of 9000 | 0, 0 | 0
1 96000 256 2667 copy | 47 82 203, 83 | 155 278 312 | 142 (6) | 0/0, 0/0 of 4500 | 0, 0 | 0
1 96000 256 2667 plugins | 48 83 2171, 84 | 574 649 1028 | 576 (0) | 0/0, 0/0 of 4500 | 0, 0 | 0
1 96000 512 5333 copy | 105 139 267, 139 | 250 317 319 | 214 (0) | 0/0, 0/0 of 2280 | 0, 0 | 0
1 96000 512 5333 plugins | 106 137 201, 137 | 624 726 815 | 626 (0) | 0/0, 0/0 of 2280 | 0, 0 | 0
8 44100 32 726 copy | 46 87 1845, 88 | 121 236 327 | 101 (0) | 2/2, 0/0 of 16560 | 0, 0 | 0
8 44100 32 726 copy-all | 45 82 222, 83 | 177 410 437 | 133 (250) | 0/0, 0/0 of 16560 | 0, 0 | 0
8 44100 32 726 plugins | 46 83 506, 84 | 300 357 361 | 303 (0) | 0/0, 0/0 of 16560 | 0, 0 | 0
8 44100 64 1451 copy | 104 138 50236, 139 | 191 282 349 | 168 (11) | 1/0, 0/0 of 8280 | 0, 0 | 0
8 44100 64 1451 copy-all | 103 137 421, 138 | 290 435 483 | 241 (125) | 0/0, 0/0 of 8280 | 0, 0 | 0
8 44100 64 1451 plugins | 104 138 222, 139 | 558 610 621 | 561 (0) | 0/0, 0/0 of 8280 | 0, 0 | 0
8 44100 128 2902 copy | 191 237 2481, 238 | 315 444 736 | 288 (5) | 0/0, 0/0 of 4140 | 0, 0 | 0
8 44100 128 2902 copy-all | 191 253 473, 254 | 495 2164 50130 | 457 (60) | 0/0, 1/0 of 4140 | 0, 0 | 1
8 44100 128 2902 plugins | 194 251 50315, 251 | 788 1091 2316 | 791 (0) | 1/0, 0/0 of 4140 | 0, 0 | 0
8 44100 256 5805 copy | 379 430 681, 430 | 591 974 50322 | 593 (2) | 0/0, 1/0 of 2100 | 0, 0 | 1
8 44100 256 5805 copy-all | 378 430 50279, 431 | 855 912 972 | 838 (31) | 1/0, 0/0 of 2100 | 0, 0 | 0
8 44100 256 5805 plugins | 377 432 636, 432 | 977 1065 51117 | 981 (0) | 0/0, 1/0 of 2100 | 0, 0 | 1
8 44100 512 11610 copy | 763 844 1112, 845 | 984 1274 50800 | 984 (0) | 0/0, 1/0 of 1080 | 0, 0 | 1
8 44100 512 11610 copy-all | 755 865 50645, 853 | 1316 1611 50891 | 1229 (14) | 1/0, 1/0 of 1080 | 0, 0 | 1
8 44100 512 11610 plugins | 758 847 1049, 847 | 1362 2726 50979 | 1365 (0) | 0/0, 1/0 of 1080 | 0, 0 | 1
8 48000 32 667 copy | 45 83 809, 84 | 125 172 268 | 104 (0) | 1/1, 0/0 of 18000 | 0, 0 | 0
8 48000 32 667 copy-all | 45 83 446, 84 | 177 345 404 | 138 (274) | 0/0, 0/0 of 18000 | 0, 0 | 0
8 48000 32 667 plugins | 46 89 357, 90 | 291 331 353 | 288 (0) | 0/0, 0/0 of 18000 | 0, 0 | 0
8 48000 64 1333 copy | 103 154 536, 154 | 198 321 50008 | 167 (0) | 0/0, 1/0 of 9000 | 0, 0 | 1
8 48000 64 1333 copy-all | 102 140 658, 141 | 282 1295 2666 | 249 (138) | 0/0, 1/0 of 9000 | 0, 0 | 0
8 48000 64 1333 plugins | 103 181 730, 182 | 518 564 569 | 521 (0) | 0/0, 0/0 of 9000 | 0, 0 | 0
8 48000 128 2667 copy | 189 244 50109, 244 | 334 496 50353 | 311 (6) | 1/0, 1/0 of 4500 | 0, 0 | 1
8 48000 128 2667 copy-all | 187 237 50223, 238 | 517 731 50116 | 478 (66) | 1/0, 1/0 of 4500 | 0, 0 | 1
8 48000 128 2667 plugins | 188 234 2298, 234 | 791 905 960 | 789 (0) | 0/0, 0/0 of 4500 | 0, 0 | 0
8 48000 256 5333 copy | 379 442 50317, 442 | 555 810 50265 | 541 (0) | 1/0, 1/0 of 2280 | 0, 0 | 1
8 48000 256 5333 copy-all | 379 459 699, 459 | 860 920 2092 | 831 (35) | 0/0, 0/0 of 2280 | 0, 0 | 0
8 48000 256 5333 plugins | 379 481 839, 479 | 979 1341 50378 | 982 (0) | 0/0, 1/0 of 2280 | 0, 0 | 1
8 48000 512 10667 copy | 755 1275 1582, 1270 | 1005 1221 50703 | 997 (1) | 0/0, 1/0 of 1140 | 0, 0 | 1
8 48000 512 10667 copy-all | 751 852 1437, 853 | 1304 1487 51378 | 1270 (17) | 0/0, 1/0 of 1140 | 0, 0 | 1
8 48000 512 10667 plugins | 754 899 1536, 900 | 1356 1446 1531 | 1359 (0) | 0/0, 0/0 of 1140 | 0, 0 | 0
8 88200 32 363 copy | 46 86 478, 86 | 143 277 50149 | 125 (0) | 1/1, 1/0 of 33120 | 0, 0 | 1
8 88200 32 363 copy-all | 46 88 50160, 88 | 180 49973 50000 | 145 (470) | 1/0, 3/1 of 33120 | 0, 0 | 2
8 88200 32 363 plugins | 47 92 984, 92 | 210 397 399 | 205 (0) | 3/1, 2/2 of 33120 | 0, 0 | 0
8 88200 64 726 copy | 103 144 339, 144 | 199 347 357 | 175 (24) | 0/0, 0/0 of 16560 | 0, 0 | 0
8 88200 64 726 copy-all | 102 139 49927, 139 | 321 2023 7276 | 258 (237) | 1/0, 2/1 of 16560 | 0, 0 | 1
8 88200 64 726 plugins | 103 147 362, 147 | 348 434 633 | 336 (0) | 0/0, 0/0 of 16560 | 0, 0 | 0
8 88200 128 1451 copy | 187 268 50307, 269 | 335 485 754 | 303 (11) | 1/0, 0/0 of 8280 | 0, 0 | 0
8 88200 128 1451 copy-all | 192 256 551, 256 | 553 666 50232 | 488 (120) | 0/0, 1/0 of 8280 | 0, 0 | 1
8 88200 128 1451 plugins | 187 264 476, 264 | 626 687 714 | 629 (0) | 0/0, 0/0 of 8280 | 0, 0 | 0
8 88200 256 2902 copy | 375 463 50468, 463 | 590 672 828 | 559 (5) | 1/0, 0/0 of 4140 | 0, 0 | 0
8 88200 256 2902 copy-all | 376 456 50261, 458 | 884 980 1000 | 842 (65) | 1/0, 0/0 of 4140 | 0, 0 | 0
8 88200 256 2902 plugins | 374 494 50261, 488 | 949 1001 50489 | 951 (0) | 1/0, 1/0 of 4140 | 0, 0 | 1
8 88200 512 5805 copy | 739 833 50703, 833 | 1132 2886 50754 | 1134 (2) | 1/0, 1/0 of 2100 | 0, 0 | 1
8 88200 512 5805 copy-all | 741 799 50685, 796 | 1659 3535 51015 | 1547 (31) | 1/0, 1/0 of 2100 | 0, 0 | 1
8 88200 512 5805 plugins | 740 862 1598, 850 | 1323 1563 50801 | 1326 (0) | 0/0, 1/0 of 2100 | 0, 0 | 1
8 96000 32 333 copy | 47 87 210, 87 | 139 377 419 | 108 (0) | 0/0, 3/3 of 36000 | 0, 0 | 0
8 96000 32 333 copy-all | 47 83 1276, 83 | 203 694 3731 | 159 (540) | 2/2, 23/22 of 36000 | 0, 0 | 0
8 96000 32 333 plugins | 48 86 354, 87 | 208 624 49956 | 204 (0) | 1/1, 2/1 of 36000 | 0, 0 | 1
8 96000 64 667 copy | 105 141 439, 142 | 210 434 527 | 174 (0) | 0/0, 0/0 of 18000 | 0, 0 | 0
8 96000 64 667 copy-all | 104 140 476, 141 | 308 432 617 | 293 (274) | 0/0, 0/0 of 18000 | 0, 0 | 0
8 96000 64 667 plugins | 104 140 390, 140 | 336 402 578 | 337 (0) | 0/0, 0/0 of 18000 | 0, 0 | 0
8 96000 128 1333 copy | 188 233 1729, 234 | 351 517 591 | 322 (13) | 1/1, 0/0 of 9000 | 0, 0 | 0
8 96000 128 1333 copy-all | 188 241 949, 241 | 544 685 50187 | 499 (132) | 0/0, 1/0 of 9000 | 0, 0 | 1
8 96000 128 1333 plugins | 190 240 50225, 240 | 611 714 745 | 613 (0) | 1/0, 0/0 of 9000 | 0, 0 | 0
8 96000 256 2667 copy | 377 422 570, 422 | 585 704 1667 | 580 (6) | 0/0, 0/0 of 4500 | 0, 0 | 0
8 96000 256 2667 copy-all | 374 423 50327, 423 | 929 1008 50428 | 884 (66) | 1/0, 1/0 of 4500 | 0, 0 | 1
8 96000 256 2667 plugins | 382 442 50363, 439 | 973 50366 50426 | 974 (0) | 2/0, 3/0 of 4500 | 0, 0 | 3
8 96000 512 5333 copy | 749 826 50701, 823 | 1088 1607 50711 | 1075 (3) | 1/0, 1/0 of 2280 | 0, 0 | 1
8 96000 512 5333 copy-all | 748 815 934, 809 | 1657 1710 50976 | 1608 (35) | 0/0, 1/0 of 2280 | 0, 0 | 1
8 96000 512 5333 plugins | 756 820 967, 819 | 1346 1481 1500 | 1350 (0) | 0/0, 0/0 of 2280 | 0, 0 | 0
```

### Transition quality (measured on synthetic signals)

**Built-in effects** (saturator and gain change places; 48 and 96 kHz; `a_reorder_in_the_live_engine_measured`): largest step 0.97 to 1.00 times the material's, level low/high 0.0 / 0.0 dB, settled difference 0.0000. Before this campaign (splice) the lowest level was: kick -9.4, snare -3.5, cymbal -8.0, bass -1.4, vocal -3.0, synth -5.4, reverb tail -4.2, delay tail -8.7 dB.

**The splice** (now only for hosted plug-ins), before → after this campaign:

| rate | material | hit dB before → after | level low dB before → after | error dB before → after | largest step (× own) before → after |
|---|---|---|---|---|---|
| 44100 | kick | -7.4 → -0.4 | -7.4 → -7.4 | -5.6 → -5.6 | 0.54 → 0.55 |
| 44100 | snare | -5.9 → -0.6 | -5.3 → -5.3 | -1.0 → -1.0 | 1.00 → 1.00 |
| 44100 | cymbal | -4.7 → -3.4 | -8.1 → -8.1 | -2.5 → -2.5 | 0.92 → 0.92 |
| 44100 | synth | -3.0 → -3.0 | -4.1 → -4.1 | -9.4 → -9.4 | 0.94 → 0.94 |
| 44100 | vocal | -3.0 → -3.0 | -2.3 → -2.3 | -14.5 → -14.5 | 0.99 → 0.99 |
| 44100 | reverb tail | -4.1 → -1.3 | -3.4 → -3.4 | -0.9 → -0.9 | 0.99 → 0.99 |
| 44100 | delay tail | 0.0 → 0.0 | -7.8 → -6.0 | -8.8 → -8.8 | 0.98 → 0.98 |
| 44100 | bass | -0.5 → -0.5 | -3.5 → -3.5 | -27.7 → -27.7 | 1.05 → 1.05 |
| 48000 | kick | -8.7 → -0.4 | -9.4 → -9.4 | -6.3 → -6.3 | 1.00 → 1.00 |
| 48000 | snare | -7.7 → -0.6 | -3.5 → -3.5 | -1.9 → -1.9 | 0.93 → 0.93 |
| 48000 | cymbal | -6.0 → -3.0 | -8.0 → -8.0 | -2.7 → -2.7 | 0.97 → 0.97 |
| 48000 | synth | -4.4 → -4.4 | -5.4 → -5.4 | -8.1 → -8.1 | 0.92 → 0.92 |
| 48000 | vocal | -3.7 → -3.7 | -3.0 → -3.0 | -12.8 → -12.8 | 0.97 → 0.97 |
| 48000 | reverb tail | -7.7 → -2.0 | -4.2 → -4.2 | -1.8 → -1.8 | 1.00 → 1.00 |
| 48000 | delay tail | 0.0 → 0.0 | -4.6 → -4.6 | -8.5 → -8.5 | 1.00 → 1.00 |
| 48000 | bass | -0.5 → -0.5 | -1.4 → -1.4 | -27.7 → -27.7 | 1.05 → 1.05 |
| 88200 | kick | -8.7 → -0.4 | -7.7 → -7.7 | -7.8 → -7.8 | 0.69 → 0.69 |
| 88200 | snare | -8.1 → -1.1 | -2.3 → -2.3 | -2.7 → -2.7 | 0.96 → 1.00 |
| 88200 | cymbal | -4.7 → -3.4 | -7.4 → -7.4 | -2.9 → -2.9 | 1.00 → 1.00 |
| 88200 | synth | -3.2 → -3.2 | -2.9 → -2.9 | -10.8 → -10.8 | 0.93 → 0.93 |
| 88200 | vocal | -2.3 → -2.3 | -1.9 → -1.9 | -16.4 → -16.4 | 1.24 → 1.24 |
| 88200 | reverb tail | -3.8 → -2.4 | -2.4 → -2.4 | -2.6 → -2.6 | 1.70 → 1.70 |
| 88200 | delay tail | 0.0 → 0.0 | -9.8 → -9.8 | -6.2 → -6.2 | 1.00 → 1.00 |
| 88200 | bass | -0.5 → -0.5 | -1.5 → -1.5 | -27.6 → -27.6 | 1.11 → 1.11 |
| 96000 | kick | -10.6 → -0.3 | -9.3 → -9.3 | -7.7 → -7.7 | 1.00 → 1.00 |
| 96000 | snare | -8.2 → -0.7 | -2.7 → -2.7 | -2.8 → -2.8 | 1.10 → 1.10 |
| 96000 | cymbal | -5.1 → -0.0 | -6.6 → -6.6 | -3.0 → -3.0 | 0.94 → 0.94 |
| 96000 | synth | -6.3 → -6.3 | -4.9 → -4.9 | -9.2 → -9.2 | 1.55 → 1.55 |
| 96000 | vocal | -4.2 → -4.2 | -2.7 → -2.7 | -13.7 → -13.7 | 1.54 → 1.54 |
| 96000 | reverb tail | -9.1 → -2.0 | -2.3 → -2.3 | -2.6 → -2.6 | 1.47 → 1.47 |
| 96000 | delay tail | 0.0 → 0.0 | -8.7 → -5.0 | -7.9 → -7.9 | 0.92 → 0.94 |
| 96000 | bass | -0.4 → -0.4 | -0.8 → -0.8 | -27.6 → -27.6 | 1.09 → 1.09 |

Full-band second difference ("bend") at 96 kHz reaches 157 times the material's for the bass (19.7 times below 20 kHz): the bass's own is about 3e-6, so the absolute value stays under -70 dBFS; unchanged by this campaign.

Spectral distance of the 20 ms after the switch from the unchanged signal (`spectrum_around_a_transition_measured`, after only):

| material (mean / worst dB) | 44.1 | 48 | 88.2 | 96 kHz |
|---|---|---|---|---|
| kick | 0.6/1.8 | 0.6/2.3 | 0.2/0.6 | 0.3/1.2 |
| snare | 0.8/0.9 | 0.7/0.8 | 0.6/0.7 | 0.6/0.6 |
| cymbal | 0.5/0.6 | 0.5/0.5 | 0.7/0.8 | 0.7/0.7 |
| synth | 0.3/0.5 | 0.3/0.5 | 0.3/0.4 | 0.3/0.5 |
| vocal | 0.3/0.5 | 0.3/0.5 | 0.2/0.4 | 0.3/0.5 |
| reverb tail | 0.5/0.5 | 0.5/0.5 | 0.6/0.6 | 0.6/0.7 |
| delay tail | 0.1/0.2 | 0.1/0.2 | 0.1/0.2 | 0.1/0.2 |
| bass | 0.2/0.6 | 0.2/0.6 | 0.2/0.6 | 0.2/0.9 |

A tone starting at the change keeps its first 3 ms within 0.2 dB; a tone stopping there leaves under 0.001 of its level 10 ms later (`a_change_where_sound_starts_or_stops`, all four rates).

### Hardware-dependent checks (not performed): how to do them

1. Real Windows and macOS: run `scripts/verify_external.ps1` / `.sh`.
2. Audio device: play a project with delay and reverb at 64 and 128 frames, 44.1 to 96 kHz; reorder, bypass and remove effects while listening; watch for dropouts in the device's counter; switch device and buffer during playback.
3. MIDI: hold keys, sustain (CC64), sostenuto (CC66) and bend on several channels; stop, seek, loop, unplug and reconnect, switch thru off; nothing may stay sounding or bent.
4. Third-party VST3: reorder two instances, bypass, replace while notes are held.

## Test results on record (audio quality and real-time campaign, 2026-12-28)

Run on the uncommitted working tree of the local branch `seamless-reorder`, from `main` at `bee867f`, on a Linux x86_64 virtual machine with 2 CPUs (rustc 1.100.1); Windows programs under Wine 9 (cross-built with rustc 1.91.1). **No run on real Windows or macOS, no audio or MIDI hardware, no third-party plug-in; nobody has listened.**

| Run | Result |
|---|---|
| `xvfb-run -a cargo test --workspace --release --locked --no-fail-fast` | exit 0; 3331 passed, 0 failed, 5 ignored |
| the same without `--release`, with `CARGO_PROFILE_DEV_DEBUG=0 CARGO_INCREMENTAL=0` | exit 0; 3331 passed, 0 failed, 5 ignored |
| tests of `yamaar-core`, `-dsp`, `-engine`, `-audio-io`, `-tests` with `opt-level = 0` for the four engine crates | exit 0; 701 passed, 0 failed, 1 ignored |
| `cargo fmt --all -- --check`, `cargo clippy --workspace --all-targets --locked -- -D warnings` | exit 0 |
| `cargo build --workspace --release --locked` | exit 0 |
| `cargo check -p yamaar-window -p yamaar-audio-io -p yamaar-midi-io --features check-foreign-backends --locked` | exit 0; type check only |
| `cargo-1.91 check --workspace --all-targets --locked -Zbuild-std` for `aarch64-apple-darwin` and `x86_64-apple-darwin` | exit 0; type check only |
| `cargo-1.91 build --workspace --release --locked` for `x86_64-pc-windows-gnu` | exit 0; cross-build |
| `cargo-1.91 test --workspace --release --locked --no-fail-fast --lib --bins --tests` for that target, under Wine 9 | **exit 101; 3198 passed, 1 failed, 4 ignored**; not native Windows |

**The Wine failure** is `the_undo_history_is_bounded_by_memory_and_the_newest_steps_survive` (`gesture_undo.rs`): 908 steps kept where 1000 are expected. Run alone five more times under Wine it passed four times and failed once, the same way. The test and the undo code are unchanged from `main`. The history budget is an eighth of the free memory the system reports, at least 32 MiB; a low reading from Wine would explain it, but the reading was not recorded, so this is a likely cause and not a proved one. The previous campaign's Wine run had 3197 passed, 0 failed.

The fifth ignored test is the measurement `callback_timing`. No existing assertion was removed or weakened; the limits in `splice_quality.rs` (new in this working tree) were tightened.

### Causes found

* **Base load spikes with several tracks:** all equaliser spectrum analysers ran their FFT in the same callback. With 8 tracks the steady p99 at 32 frames fell from about 226 to about 90 µs when they were staggered.
* **Jump between echoes of a delay (up to 2.43 times the larger step of the two orders):** a new echo began between the analysis and the switch, so the filter no longer fitted. The explanation given in the earlier section (noise grains at about -44 dBFS) was wrong. Now re-checked and redone; measured 0.90.

### Callback times (measured)

`callback_timing` (see its file header for the columns), 100 changes of order per line, microseconds, `LiveEngine::process` called directly; looped noise through reverb, delay, EQ and compressor on each track. **There is no audio device or driver.** "Repeatable CPU worst" is, per block position after a change, the median CPU time over all changes, then the largest: it shows work done at every change, not interruptions.

Release, all combinations (one run):

```
tracks rate buffer deadline | steady: wall p50 p99 max, CPU p99 | change: worst wall per change p50 p99 max | repeatable CPU worst (at block) | late by wall/by CPU: steady, change | page faults per change, most in a callback | late change callbacks interrupted
1 44100 32 726 | 7 29 68, 30 | 176 230 235 | 165 (0) | 0/0, 0/0 of 13800 | 0, 0 | 0
1 44100 64 1451 | 13 36 146, 36 | 329 369 381 | 330 (0) | 0/0, 0/0 of 6900 | 0, 0 | 0
1 44100 128 2902 | 26 53 79, 53 | 456 539 544 | 458 (0) | 0/0, 0/0 of 3500 | 0, 0 | 0
1 44100 256 5805 | 52 95 297, 93 | 499 569 570 | 500 (0) | 0/0, 0/0 of 1800 | 0, 0 | 0
1 44100 512 11610 | 120 141 157, 141 | 549 631 723 | 550 (0) | 0/0, 0/0 of 900 | 0, 0 | 0
1 48000 32 667 | 7 29 74, 30 | 163 210 212 | 156 (0) | 0/0, 0/0 of 15000 | 0, 0 | 0
1 48000 64 1333 | 14 36 63, 37 | 292 342 348 | 292 (0) | 0/0, 0/0 of 7500 | 0, 0 | 0
1 48000 128 2667 | 26 54 78, 54 | 457 517 525 | 458 (0) | 0/0, 0/0 of 3800 | 0, 0 | 0
1 48000 256 5333 | 52 87 108, 87 | 491 600 610 | 490 (0) | 0/0, 0/0 of 1900 | 0, 0 | 0
1 48000 512 10667 | 120 141 228, 142 | 559 635 727 | 560 (0) | 0/0, 0/0 of 1000 | 0, 0 | 0
1 88200 32 363 | 7 29 60, 29 | 96 126 127 | 90 (0) | 0/0, 0/0 of 27600 | 0, 0 | 0
1 88200 64 726 | 13 35 68, 36 | 179 203 211 | 163 (0) | 0/0, 0/0 of 13800 | 0, 0 | 0
1 88200 128 1451 | 26 51 132, 52 | 328 410 414 | 329 (0) | 0/0, 0/0 of 6900 | 0, 0 | 0
1 88200 256 2902 | 51 85 101, 85 | 455 541 545 | 456 (0) | 0/0, 0/0 of 3500 | 0, 0 | 0
1 88200 512 5805 | 116 137 148, 138 | 507 568 588 | 508 (0) | 0/0, 0/0 of 1800 | 0, 0 | 0
1 96000 32 333 | 7 29 60, 29 | 89 114 155 | 84 (0) | 0/0, 0/0 of 30000 | 0, 0 | 0
1 96000 64 667 | 13 35 108, 36 | 163 201 205 | 160 (0) | 0/0, 0/0 of 15000 | 0, 0 | 0
1 96000 128 1333 | 26 56 238, 57 | 306 371 401 | 307 (0) | 0/0, 0/0 of 7500 | 0, 0 | 0
1 96000 256 2667 | 51 86 150, 86 | 466 550 550 | 468 (0) | 0/0, 0/0 of 3800 | 0, 0 | 0
1 96000 512 5333 | 118 140 236, 140 | 514 588 679 | 514 (0) | 0/0, 0/0 of 1900 | 0, 0 | 0
8 44100 32 726 | 51 88 277, 89 | 259 295 299 | 258 (0) | 0/0, 0/0 of 13800 | 0, 0 | 0
8 44100 64 1451 | 116 144 233, 144 | 454 504 511 | 456 (0) | 0/0, 0/0 of 6900 | 0, 0 | 0
8 44100 128 2902 | 222 268 297, 268 | 690 767 807 | 692 (0) | 0/0, 0/0 of 3500 | 0, 0 | 0
8 44100 256 5805 | 432 464 532, 464 | 905 993 1570 | 906 (0) | 0/0, 0/0 of 1800 | 0, 0 | 0
8 44100 512 11610 | 862 1086 2269, 1087 | 1331 1431 1435 | 1333 (0) | 0/0, 0/0 of 900 | 0, 0 | 0
8 48000 32 667 | 51 87 198, 88 | 242 374 820 | 242 (0) | 0/0, 2/2 of 15000 | 0, 0 | 0
8 48000 64 1333 | 118 255 797, 256 | 441 809 938 | 441 (0) | 0/0, 0/0 of 7500 | 0, 0 | 0
8 48000 128 2667 | 225 588 1551, 592 | 712 1775 2357 | 689 (0) | 0/0, 0/0 of 3800 | 0, 0 | 0
8 48000 256 5333 | 437 977 2044, 978 | 910 1285 1294 | 912 (0) | 0/0, 0/0 of 1900 | 0, 0 | 0
8 48000 512 10667 | 856 1219 1284, 1220 | 1335 1924 2007 | 1337 (0) | 0/0, 0/0 of 1000 | 0, 0 | 0
8 88200 32 363 | 54 99 633, 99 | 195 703 995 | 180 (0) | 12/12, 60/60 of 27600 | 0, 0 | 0
8 88200 64 726 | 122 179 1029, 179 | 305 372 398 | 299 (0) | 2/2, 0/0 of 13800 | 0, 0 | 0
8 88200 128 1451 | 225 273 3583, 272 | 576 632 635 | 577 (0) | 1/0, 0/0 of 6900 | 0, 0 | 0
8 88200 256 2902 | 436 486 675, 483 | 885 959 2560 | 886 (0) | 0/0, 0/0 of 3500 | 0, 0 | 0
8 88200 512 5805 | 851 900 970, 900 | 1296 1382 1464 | 1298 (0) | 0/0, 0/0 of 1800 | 0, 0 | 0
8 96000 32 333 | 55 91 299, 91 | 171 261 270 | 169 (0) | 0/0, 0/0 of 30000 | 0, 0 | 0
8 96000 64 667 | 124 151 257, 151 | 290 341 348 | 283 (0) | 0/0, 0/0 of 15000 | 0, 0 | 0
8 96000 128 1333 | 228 269 308, 269 | 544 598 608 | 545 (0) | 0/0, 0/0 of 7500 | 0, 0 | 0
8 96000 256 2667 | 443 490 636, 491 | 872 960 1102 | 874 (0) | 0/0, 0/0 of 3800 | 0, 0 | 0
8 96000 512 5333 | 861 944 1105, 945 | 1326 1459 1488 | 1328 (0) | 0/0, 0/0 of 1900 | 0, 0 | 0
```

Debug, all combinations (one run):

```
tracks rate buffer deadline | steady: wall p50 p99 max, CPU p99 | change: worst wall per change p50 p99 max | repeatable CPU worst (at block) | late by wall/by CPU: steady, change | page faults per change, most in a callback | late change callbacks interrupted
1 44100 32 726 | 7 30 57, 30 | 228 274 321 | 226 (0) | 0/0, 0/0 of 13800 | 0, 0 | 0
1 44100 64 1451 | 14 37 59, 38 | 446 489 496 | 447 (0) | 0/0, 0/0 of 6900 | 0, 0 | 0
1 44100 128 2902 | 26 60 75, 60 | 612 715 853 | 613 (0) | 0/0, 0/0 of 3500 | 0, 0 | 0
1 44100 256 5805 | 52 88 104, 88 | 651 703 717 | 652 (0) | 0/0, 0/0 of 1800 | 0, 0 | 0
1 44100 512 11610 | 124 149 183, 147 | 699 761 781 | 700 (0) | 0/0, 0/0 of 900 | 0, 0 | 0
1 48000 32 667 | 7 30 46, 30 | 216 270 388 | 212 (0) | 0/0, 0/0 of 15000 | 0, 0 | 0
1 48000 64 1333 | 14 37 120, 38 | 411 626 627 | 412 (0) | 0/0, 0/0 of 7500 | 0, 0 | 0
1 48000 128 2667 | 26 61 93, 61 | 613 784 786 | 615 (0) | 0/0, 0/0 of 3800 | 0, 0 | 0
1 48000 256 5333 | 52 87 105, 88 | 645 747 748 | 645 (0) | 0/0, 0/0 of 1900 | 0, 0 | 0
1 48000 512 10667 | 123 142 163, 143 | 718 783 794 | 719 (0) | 0/0, 0/0 of 1000 | 0, 0 | 0
1 88200 32 363 | 7 29 57, 30 | 128 180 201 | 120 (0) | 0/0, 0/0 of 27600 | 0, 0 | 0
1 88200 64 726 | 13 36 270, 36 | 239 280 285 | 231 (0) | 0/0, 0/0 of 13800 | 0, 0 | 0
1 88200 128 1451 | 26 54 197, 55 | 444 497 589 | 445 (0) | 0/0, 0/0 of 6900 | 0, 0 | 0
1 88200 256 2902 | 52 87 236, 87 | 627 691 704 | 629 (0) | 0/0, 0/0 of 3500 | 0, 0 | 0
1 88200 512 5805 | 120 143 198, 144 | 669 728 732 | 670 (0) | 0/0, 0/0 of 1800 | 0, 0 | 0
1 96000 32 333 | 7 29 167, 30 | 115 185 190 | 112 (0) | 0/0, 0/0 of 30000 | 0, 0 | 0
1 96000 64 667 | 13 36 167, 37 | 230 554 646 | 214 (0) | 0/0, 0/0 of 15000 | 0, 0 | 0
1 96000 128 1333 | 26 58 103, 58 | 413 506 528 | 412 (0) | 0/0, 0/0 of 7500 | 0, 0 | 0
1 96000 256 2667 | 52 87 108, 88 | 620 725 746 | 622 (0) | 0/0, 0/0 of 3800 | 0, 0 | 0
1 96000 512 5333 | 119 152 387, 153 | 671 838 912 | 673 (0) | 0/0, 0/0 of 1900 | 0, 0 | 0
8 44100 32 726 | 53 92 1434, 93 | 326 374 374 | 326 (0) | 3/3, 0/0 of 13800 | 0, 0 | 0
8 44100 64 1451 | 121 150 263, 150 | 593 1081 1090 | 594 (0) | 0/0, 0/0 of 6900 | 0, 0 | 0
8 44100 128 2902 | 224 276 722, 276 | 867 963 1023 | 870 (0) | 0/0, 0/0 of 3500 | 0, 0 | 0
8 44100 256 5805 | 434 473 586, 473 | 1067 1122 1125 | 1070 (0) | 0/0, 0/0 of 1800 | 0, 0 | 0
8 44100 512 11610 | 876 967 1303, 967 | 1511 1567 1606 | 1514 (0) | 0/0, 0/0 of 900 | 0, 0 | 0
8 48000 32 667 | 52 88 233, 89 | 303 347 352 | 303 (0) | 0/0, 0/0 of 15000 | 0, 0 | 0
8 48000 64 1333 | 119 144 235, 145 | 546 606 637 | 548 (0) | 0/0, 0/0 of 7500 | 0, 0 | 0
8 48000 128 2667 | 223 275 359, 275 | 858 916 946 | 860 (0) | 0/0, 0/0 of 3800 | 0, 0 | 0
8 48000 256 5333 | 438 494 679, 495 | 1075 1181 4032 | 1076 (0) | 0/0, 0/0 of 1900 | 0, 0 | 0
8 48000 512 10667 | 863 952 1180, 955 | 1499 1660 1796 | 1501 (0) | 0/0, 0/0 of 1000 | 0, 0 | 0
8 88200 32 363 | 54 92 172, 93 | 205 269 280 | 205 (0) | 0/0, 0/0 of 27600 | 0, 0 | 0
8 88200 64 726 | 122 149 237, 150 | 365 404 412 | 364 (0) | 0/0, 0/0 of 13800 | 0, 0 | 0
8 88200 128 1451 | 227 277 400, 277 | 684 752 767 | 686 (0) | 0/0, 0/0 of 6900 | 0, 0 | 0
8 88200 256 2902 | 438 491 590, 490 | 1036 1102 1105 | 1038 (0) | 0/0, 0/0 of 3500 | 0, 0 | 0
8 88200 512 5805 | 855 931 1098, 918 | 1460 1564 1627 | 1461 (0) | 0/0, 0/0 of 1800 | 0, 0 | 0
8 96000 32 333 | 55 93 1387, 93 | 194 294 346 | 193 (0) | 2/1, 1/0 of 30000 | 0, 0 | 0
8 96000 64 667 | 125 153 309, 154 | 348 414 425 | 346 (0) | 0/0, 0/0 of 15000 | 0, 0 | 0
8 96000 128 1333 | 232 274 441, 275 | 655 732 745 | 657 (0) | 0/0, 0/0 of 7500 | 0, 1 | 0
8 96000 256 2667 | 447 501 698, 499 | 1039 1131 1194 | 1041 (0) | 0/0, 0/0 of 3800 | 0, 0 | 0
8 96000 512 5333 | 865 1020 1145, 1021 | 1486 1620 1667 | 1488 (0) | 0/0, 0/0 of 1900 | 0, 0 | 0
```

Difficult 8-track combinations repeated (Release: 6 runs, and 6 more under `chrt -f 80 taskset -c 1`; Debug: 6 runs):

| 8 tracks | deadline µs | Release repeatable worst µs | late changes per run, Release | Debug repeatable worst µs | late changes per run, Debug |
|---|---|---|---|---|---|
| 88.2 kHz / 32 | 363 | 181-195 | 0-2 of 27600 | 205-228 | 0 of 27600 |
| 88.2 kHz / 64 | 726 | 306-328 | 0, except 7 and 51 in two `chrt` runs, of 13800 | 364-383 | 0-2 of 13800 |
| 96 kHz / 32 | 333 | 160-179 | 0 of 30000 | 193-200 | 0-1 of 30000 |

The single full Release run above had 60 late change callbacks (of 27600) at 8 tracks 88.2/32, more than any repeat, and late steady callbacks too. Late counts move from run to run, appear without edits and also count as CPU time (which this virtual machine inflates); that they come from the machine is likely, not proved. **Deadline misses have not been eliminated.**

Against the previous campaign (its tables follow below; its harness did not measure CPU time): steady p99 at 8 tracks and 32 frames fell from 226-235 to 87-99 µs in Release (the 1.6 ms stalls aside); the typical change at 8 tracks went from 243 to 195 µs (88.2/32) and from 241 to 171 µs (96/32). Some large-buffer changes at 88.2/96 kHz now cost more (for example 8 tracks 88.2/512: 1072 to 1296 µs, deadline 5805), because the filter order there is 128 instead of 64.

### Transition quality (measured on synthetic signals)

`cargo test --release --locked -p yamaar-tests --test splice_quality -- --nocapture`. First table: the splice alone with the "new" sound equal to the old, so every difference is its own. `hit dB` is the level of a hit's first 3 ms when the switch falls around it; `bend` the second difference; the audible columns are below 20 kHz and only worked out above 50 kHz.

```
rate | material | largest step (x own) | level low / high dB | error dB | mean level dB | bend (x own) | hit dB | audible step, bend (x own)
44100 | kick | 0.54 | -7.4 / 1.4 | -5.6 | 0.45 | 0.55 | -7.4 | 0.00, 0.00
44100 | snare | 1.00 | -5.3 / 3.9 | -1.0 | 0.77 | 0.93 | -5.9 | 0.00, 0.00
44100 | cymbal | 0.92 | -8.1 / 1.2 | -2.5 | 0.66 | 0.93 | -4.7 | 0.00, 0.00
44100 | synth | 0.94 | -4.1 / 0.9 | -9.4 | 0.31 | 0.89 | -3.0 | 0.00, 0.00
44100 | vocal | 0.99 | -2.3 / 2.4 | -14.5 | 0.41 | 0.98 | -3.0 | 0.00, 0.00
44100 | reverb tail | 0.99 | -3.4 / 2.7 | -0.9 | 0.58 | 0.98 | -4.1 | 0.00, 0.00
44100 | delay tail | 0.98 | -7.8 / 0.0 | -8.8 | 0.34 | 0.98 | 0.0 | 0.00, 0.00
44100 | bass | 1.05 | -3.5 / 0.4 | -27.7 | 0.14 | 1.21 | -0.5 | 0.00, 0.00
48000 | kick | 1.00 | -9.4 / 0.9 | -6.3 | 0.46 | 1.00 | -8.7 | 0.00, 0.00
48000 | snare | 0.93 | -3.5 / 4.1 | -1.9 | 0.64 | 0.99 | -7.7 | 0.00, 0.00
48000 | cymbal | 0.97 | -8.0 / 0.9 | -2.7 | 0.64 | 1.01 | -6.0 | 0.00, 0.00
48000 | synth | 0.92 | -5.4 / 1.3 | -8.1 | 0.41 | 0.89 | -4.4 | 0.00, 0.00
48000 | vocal | 0.97 | -3.0 / 2.8 | -12.8 | 0.57 | 1.00 | -3.7 | 0.00, 0.00
48000 | reverb tail | 1.00 | -4.2 / 3.1 | -1.8 | 0.58 | 1.04 | -7.7 | 0.00, 0.00
48000 | delay tail | 1.00 | -4.6 / 0.1 | -8.5 | 0.24 | 1.00 | 0.0 | 0.00, 0.00
48000 | bass | 1.05 | -1.4 / 0.4 | -27.7 | 0.13 | 1.18 | -0.5 | 0.00, 0.00
88200 | kick | 0.69 | -7.7 / 0.8 | -7.8 | 0.22 | 0.70 | -8.7 | 0.69, 0.70
88200 | snare | 0.96 | -2.3 / 2.1 | -2.7 | 0.38 | 0.98 | -8.1 | 0.91, 1.00
88200 | cymbal | 1.00 | -7.4 / 0.6 | -2.9 | 0.53 | 1.00 | -4.7 | 1.20, 1.00
88200 | synth | 0.93 | -2.9 / 0.8 | -10.8 | 0.24 | 8.95 | -3.2 | 0.93, 0.89
88200 | vocal | 1.24 | -1.9 / 1.9 | -16.4 | 0.31 | 4.41 | -2.3 | 0.98, 0.99
88200 | reverb tail | 1.70 | -2.4 / 0.9 | -2.6 | 0.55 | 2.35 | -3.8 | 0.83, 0.86
88200 | delay tail | 1.00 | -9.8 / 0.0 | -6.2 | 0.40 | 1.00 | 0.0 | 1.00, 1.00
88200 | bass | 1.11 | -1.5 / 0.4 | -27.6 | 0.11 | 79.54 | -0.5 | 1.05, 1.23
96000 | kick | 1.00 | -9.3 / 0.6 | -7.7 | 0.25 | 1.00 | -10.6 | 1.00, 1.00
96000 | snare | 1.10 | -2.7 / 2.2 | -2.8 | 0.37 | 1.04 | -8.2 | 0.98, 0.91
96000 | cymbal | 0.94 | -6.6 / 0.6 | -3.0 | 0.57 | 0.93 | -5.1 | 1.22, 1.14
96000 | synth | 1.55 | -4.9 / 0.7 | -9.2 | 0.44 | 18.40 | -6.3 | 0.92, 0.89
96000 | vocal | 1.54 | -2.7 / 2.8 | -13.7 | 0.58 | 7.10 | -4.2 | 0.99, 0.96
96000 | reverb tail | 1.47 | -2.3 / 0.6 | -2.6 | 0.52 | 1.88 | -9.1 | 0.89, 0.95
96000 | delay tail | 0.92 | -8.7 / 0.0 | -7.9 | 0.33 | 0.91 | 0.0 | 0.92, 0.91
96000 | bass | 1.09 | -0.8 / 0.5 | -27.6 | 0.10 | 156.59 | -0.4 | 1.06, 1.29
```

Second table: a saturator and a gain that change places in the live engine, against the engine playing either order throughout.

```
rate | material | orders differ dB | largest step (x larger of the two) | level low / high dB | settled
48000 | kick | 21.7 | 1.00 | 0.0 / 0.0 | 0.0000
48000 | snare | 16.3 | 1.00 | -0.6 / 0.0 | 0.0000
48000 | cymbal | 14.2 | 1.00 | -0.4 / 0.0 | 0.0000
48000 | synth | 19.5 | 1.00 | 0.0 / 0.0 | 0.0000
48000 | vocal | 19.9 | 1.00 | 0.0 / 0.0 | 0.0000
48000 | reverb tail | 10.5 | 1.00 | -2.4 / 0.0 | 0.0000
48000 | delay tail | 14.5 | 0.90 | 0.0 / 0.0 | 0.0000
48000 | bass | 26.3 | 1.02 | 0.0 / 0.0 | 0.0000
96000 | kick | 21.7 | 1.00 | 0.0 / 0.0 | 0.0000
96000 | snare | 16.3 | 1.00 | -0.2 / 0.0 | 0.0000
96000 | cymbal | 14.2 | 1.00 | -0.1 / 0.0 | 0.0000
96000 | synth | 19.5 | 1.00 | 0.0 / 0.0 | 0.0000
96000 | vocal | 19.9 | 1.00 | 0.0 / 0.0 | 0.0000
96000 | reverb tail | 10.3 | 0.97 | -2.1 / 0.0 | 0.0000
96000 | delay tail | 14.5 | 0.90 | -0.0 / 0.0 | 0.0000
96000 | bass | 26.3 | 1.10 | 0.0 / 0.0 | 0.0000
```

Against the previous campaign: the lowest level in the first table went from -24.4 to -9.8 dB; error for synth / voice / bass at 96 kHz from -3.4 / -3.2 / -8.5 to -9.2 / -13.7 / -27.6 dB; the delay-tail step in the engine from 2.43 to 0.90. Worse: the full-band step on some 88.2/96 kHz material (up to 1.70, before at most 1.15; audible band up to 1.22).

## Test results on record (callback time of a change of order, 2026-12-28)

Run on the uncommitted working tree of the local branch `seamless-reorder`, from `main` at `bee867f`, on a Linux x86_64 virtual machine with 2 CPUs (rustc 1.100.1); Windows programs under Wine 9 (cross-built with rustc 1.91.1). **No run on real Windows or macOS, no audio or MIDI hardware, no third-party plug-in; nobody has listened.**

| Run | Result |
|---|---|
| `xvfb-run -a cargo test --workspace --release --locked --no-fail-fast` | exit 0; 3329 passed, 0 failed, 5 ignored |
| the same without `--release`, with `CARGO_PROFILE_DEV_DEBUG=0 CARGO_INCREMENTAL=0` | exit 0; 3329 passed, 0 failed, 5 ignored |
| `cargo fmt --all -- --check`, `cargo clippy --workspace --all-targets --locked -- -D warnings` | exit 0 |
| `cargo build --workspace --release --locked` | exit 0 |
| `cargo check -p yamaar-window -p yamaar-audio-io -p yamaar-midi-io --features check-foreign-backends --locked` | exit 0; type check only |
| `cargo-1.91 check --workspace --all-targets --locked -Zbuild-std` for `aarch64-apple-darwin` and `x86_64-apple-darwin` | exit 0; type check only |
| `cargo-1.91 build --workspace --release --locked` for `x86_64-pc-windows-gnu` | exit 0; cross-build |
| `cargo-1.91 test --workspace --release --locked --no-fail-fast --lib --bins --tests` for that target, under Wine 9 | exit 0; 3197 passed, 0 failed, 4 ignored; **not native Windows** |

The additional ignored test is the measurement `callback_timing`. No existing assertion was removed or weakened. In `live_callback_does_not_allocate_while_the_order_of_effects_changes` the first three changes are now run as five blocks of 16 and one of 64 frames (before: one of 64), so that the preparation over several callbacks is covered.

### Callback times (measured)

`cargo test --release --locked -p yamaar-tests --test callback_timing -- --ignored --nocapture`, and the same without `--release`. Times in microseconds of `LiveEngine::process` called directly, looped noise through reverb, delay, EQ and compressor on each of 1 or 8 tracks, 100 changes of order on one track per line. **The audio device and driver are simulated (there are none); a virtual machine also interrupts the process now and then, which shows in the single maxima.**

Release, before (only the first 2000 callbacks without a change were counted):

```
tracks rate buffer deadline_us | steady p50 p99 max | change: p50 p99 max | over deadline: steady change
1 44100 32 726 | 7 29 52 | 542 585 588 | 0/2000 0/13800
1 44100 64 1451 | 13 36 50 | 1000 1046 1136 | 0/2000 0/6900
1 44100 128 2902 | 26 57 70 | 564 607 613 | 0/2000 0/3500
1 44100 256 5805 | 52 86 100 | 589 669 688 | 0/2000 0/1800
1 44100 512 11610 | 122 151 1893 | 1153 1198 1212 | 0/2000 0/900
1 48000 32 667 | 7 29 43 | 544 583 649 | 0/2000 0/15000
1 48000 64 1333 | 13 35 53 | 553 594 606 | 0/2000 0/7500
1 48000 128 2667 | 26 51 61 | 567 602 626 | 0/2000 0/3800
1 48000 256 5333 | 52 85 99 | 602 657 663 | 0/2000 0/1900
1 48000 512 10667 | 120 140 260 | 652 713 715 | 0/2000 0/1000
1 88200 32 363 | 7 28 46 | 620 672 693 | 0/2000 100/27600
1 88200 64 726 | 13 35 51 | 1094 1126 1248 | 0/2000 100/13800
1 88200 128 1451 | 25 51 68 | 1113 1155 1157 | 0/2000 0/6900
1 88200 256 2902 | 51 86 181 | 1139 1181 1182 | 0/2000 0/3500
1 88200 512 5805 | 118 149 1246 | 735 774 776 | 0/2000 0/1800
1 96000 32 333 | 7 28 42 | 636 680 710 | 0/2000 100/30000
1 96000 64 667 | 13 35 48 | 643 680 687 | 0/2000 9/15000
1 96000 128 1333 | 26 53 65 | 660 702 719 | 0/2000 0/7500
1 96000 256 2667 | 52 85 140 | 686 718 719 | 0/2000 0/3800
1 96000 512 5333 | 120 138 211 | 759 820 823 | 0/2000 0/1900
8 44100 32 726 | 53 236 267 | 619 648 654 | 0/2000 0/13800
8 44100 64 1451 | 100 287 297 | 671 856 858 | 0/2000 0/6900
8 44100 128 2902 | 199 389 453 | 1286 1480 1506 | 0/2000 0/3500
8 44100 256 5805 | 398 590 889 | 967 1010 1012 | 0/2000 0/1800
8 44100 512 11610 | 939 1526 1679 | 1505 1589 1611 | 0/2000 0/900
8 48000 32 667 | 51 228 252 | 616 657 675 | 0/2000 1/15000
8 48000 64 1333 | 101 285 292 | 1165 1354 1361 | 0/2000 6/7500
8 48000 128 2667 | 201 390 419 | 781 850 946 | 0/2000 0/3800
8 48000 256 5333 | 396 593 2190 | 990 1199 1223 | 0/2000 0/1900
8 48000 512 10667 | 908 982 1133 | 1361 1497 2969 | 0/2000 0/1000
8 88200 32 363 | 53 234 241 | 696 748 1814 | 0/2000 102/27600
8 88200 64 726 | 104 286 297 | 759 806 814 | 0/2000 95/13800
8 88200 128 1451 | 206 391 411 | 858 1055 1073 | 0/2000 0/6900
8 88200 256 2902 | 397 589 670 | 1052 1261 1547 | 0/2000 0/3500
8 88200 512 5805 | 904 976 1184 | 1423 3038 6101 | 0/2000 1/1800
8 96000 32 333 | 54 232 287 | 717 751 768 | 0/2000 101/30000
8 96000 64 667 | 106 287 316 | 771 834 1719 | 0/2000 105/15000
8 96000 128 1333 | 210 396 537 | 874 1084 1086 | 0/2000 0/7500
8 96000 256 2667 | 406 603 796 | 1066 1145 1167 | 0/2000 0/3800
8 96000 512 5333 | 916 999 1317 | 1595 1700 1703 | 0/2000 0/1900
```

Release, after:

```
tracks rate buffer deadline_us | steady p50 p99 max | change: worst callback per change p50 p99 max | over deadline: steady change | slowest callback after a change (median index)
1 44100 32 726 | 7 29 191 | 324 409 445 | 0/13800 0/13800 | 0
1 44100 64 1451 | 13 35 56 | 444 512 524 | 0/6900 0/6900 | 0
1 44100 128 2902 | 26 53 73 | 465 538 545 | 0/3500 0/3500 | 0
1 44100 256 5805 | 52 85 103 | 492 556 562 | 0/1800 0/1800 | 0
1 44100 512 11610 | 121 140 148 | 558 630 642 | 0/900 0/900 | 0
1 48000 32 667 | 7 29 44 | 304 349 366 | 0/15000 0/15000 | 0
1 48000 64 1333 | 13 35 52 | 445 529 531 | 0/7500 0/7500 | 0
1 48000 128 2667 | 26 55 67 | 461 524 535 | 0/3800 0/3800 | 0
1 48000 256 5333 | 52 84 89 | 493 565 573 | 0/1900 0/1900 | 0
1 48000 512 10667 | 120 137 161 | 548 621 631 | 0/1000 0/1000 | 0
1 88200 32 363 | 7 28 52 | 93 118 124 | 0/27600 0/27600 | 0
1 88200 64 726 | 13 35 53 | 182 218 235 | 0/13800 0/13800 | 0
1 88200 128 1451 | 26 51 70 | 260 311 342 | 0/6900 0/6900 | 0
1 88200 256 2902 | 51 84 94 | 292 338 338 | 0/3500 0/3500 | 0
1 88200 512 5805 | 118 137 152 | 334 393 404 | 0/1800 0/1800 | 0
1 96000 32 333 | 7 28 47 | 89 115 192 | 0/30000 0/30000 | 0
1 96000 64 667 | 13 37 68 | 167 193 209 | 0/15000 0/15000 | 0
1 96000 128 1333 | 26 53 71 | 260 299 300 | 0/7500 0/7500 | 0
1 96000 256 2667 | 51 84 94 | 285 321 329 | 0/3800 0/3800 | 0
1 96000 512 5333 | 119 137 150 | 347 396 397 | 0/1900 0/1900 | 0
8 44100 32 726 | 51 230 267 | 396 463 464 | 0/13800 0/13800 | 0
8 44100 64 1451 | 101 288 403 | 572 810 817 | 0/6900 0/6900 | 0
8 44100 128 2902 | 200 390 451 | 688 931 932 | 0/3500 0/3500 | 0
8 44100 256 5805 | 396 589 631 | 871 943 953 | 0/1800 0/1800 | 0
8 44100 512 11610 | 917 988 1208 | 1394 1497 1499 | 0/900 0/900 | 0
8 48000 32 667 | 52 230 290 | 379 438 499 | 0/15000 0/15000 | 0
8 48000 64 1333 | 101 286 305 | 573 768 791 | 0/7500 0/7500 | 0
8 48000 128 2667 | 201 392 1070 | 682 761 762 | 0/3800 0/3800 | 0
8 48000 256 5333 | 394 585 762 | 897 1108 1118 | 0/1900 0/1900 | 0
8 48000 512 10667 | 909 984 1200 | 1255 1319 1326 | 0/1000 0/1000 | 0
8 88200 32 363 | 53 226 258 | 243 1561 1913 | 0/27600 3/27600 | 47
8 88200 64 726 | 103 287 396 | 312 393 2503 | 0/13800 1/13800 | 0
8 88200 128 1451 | 205 391 555 | 475 678 683 | 0/6900 0/6900 | 0
8 88200 256 2902 | 397 586 649 | 679 903 2487 | 0/3500 0/3500 | 0
8 88200 512 5805 | 904 978 1101 | 1072 1155 1179 | 0/1800 0/1800 | 1
8 96000 32 333 | 54 227 313 | 241 299 299 | 0/30000 0/30000 | 27
8 96000 64 667 | 104 286 486 | 298 395 421 | 0/15000 0/15000 | 5
8 96000 128 1333 | 207 388 586 | 485 681 692 | 0/7500 0/7500 | 0
8 96000 256 2667 | 404 591 776 | 675 827 959 | 0/3800 0/3800 | 0
8 96000 512 5333 | 902 1005 1146 | 1190 1306 1388 | 0/1900 0/1900 | 0
```

Debug, after:

```
tracks rate buffer deadline_us | steady p50 p99 max | change: worst callback per change p50 p99 max | over deadline: steady change | slowest callback after a change (median index)
1 44100 32 726 | 7 30 73 | 434 470 471 | 0/13800 0/13800 | 0
1 44100 64 1451 | 13 36 50 | 585 665 1221 | 0/6900 0/6900 | 0
1 44100 128 2902 | 26 53 73 | 612 709 720 | 0/3500 0/3500 | 0
1 44100 256 5805 | 52 86 108 | 639 719 729 | 0/1800 0/1800 | 0
1 44100 512 11610 | 123 138 163 | 708 771 772 | 0/900 0/900 | 0
1 48000 32 667 | 7 30 57 | 403 467 516 | 0/15000 0/15000 | 0
1 48000 64 1333 | 13 37 230 | 598 652 669 | 0/7500 0/7500 | 0
1 48000 128 2667 | 26 53 69 | 612 678 686 | 0/3800 0/3800 | 0
1 48000 256 5333 | 52 86 99 | 644 701 727 | 0/1900 0/1900 | 0
1 48000 512 10667 | 121 140 146 | 692 755 761 | 0/1000 0/1000 | 0
1 88200 32 363 | 7 29 55 | 123 155 157 | 0/27600 0/27600 | 0
1 88200 64 726 | 13 36 79 | 235 268 269 | 0/13800 0/13800 | 0
1 88200 128 1451 | 26 51 72 | 336 387 401 | 0/6900 0/6900 | 0
1 88200 256 2902 | 52 86 206 | 370 456 604 | 0/3500 0/3500 | 0
1 88200 512 5805 | 120 138 185 | 413 456 465 | 0/1800 0/1800 | 0
1 96000 32 333 | 7 29 71 | 117 139 144 | 0/30000 0/30000 | 0
1 96000 64 667 | 13 36 61 | 219 254 262 | 0/15000 0/15000 | 0
1 96000 128 1333 | 26 53 74 | 339 379 386 | 0/7500 0/7500 | 0
1 96000 256 2667 | 52 86 94 | 361 403 419 | 0/3800 0/3800 | 0
1 96000 512 5333 | 121 141 154 | 427 471 475 | 0/1900 0/1900 | 0
8 44100 32 726 | 51 242 650 | 516 584 646 | 0/13800 0/13800 | 0
8 44100 64 1451 | 101 294 319 | 738 938 984 | 0/6900 0/6900 | 0
8 44100 128 2902 | 199 397 611 | 841 1048 1100 | 0/3500 0/3500 | 0
8 44100 256 5805 | 397 594 619 | 1025 1082 1101 | 0/1800 0/1800 | 0
8 44100 512 11610 | 929 980 998 | 1545 1633 1637 | 0/900 0/900 | 0
8 48000 32 667 | 51 235 2197 | 479 540 543 | 1/15000 0/15000 | 0
8 48000 64 1333 | 101 294 313 | 729 925 963 | 0/7500 0/7500 | 0
8 48000 128 2667 | 200 397 482 | 841 922 927 | 0/3800 0/3800 | 0
8 48000 256 5333 | 394 590 620 | 1027 1239 1243 | 0/1900 0/1900 | 0
8 48000 512 10667 | 899 991 1023 | 1407 1480 1512 | 0/1000 0/1000 | 0
8 88200 32 363 | 53 237 371 | 249 266 271 | 1/27600 0/27600 | 31
8 88200 64 726 | 103 291 313 | 363 428 437 | 0/13800 0/13800 | 0
8 88200 128 1451 | 206 399 682 | 557 758 758 | 0/6900 0/6900 | 0
8 88200 256 2902 | 397 593 657 | 738 977 979 | 0/3500 0/3500 | 0
8 88200 512 5805 | 898 978 1170 | 1114 1184 1219 | 0/1800 0/1800 | 0
8 96000 32 333 | 55 239 310 | 252 291 628 | 0/30000 3/30000 | 19
8 96000 64 667 | 105 292 364 | 355 453 457 | 0/15000 0/15000 | 0
8 96000 128 1333 | 209 401 481 | 569 787 788 | 0/7500 0/7500 | 0
8 96000 256 2667 | 405 600 736 | 750 937 971 | 0/3800 0/3800 | 0
8 96000 512 5333 | 919 996 1240 | 1292 1396 1405 | 0/1900 0/1900 | 0
```

### Transition quality (measured on synthetic signals)

`cargo test --release --locked -p yamaar-tests --test splice_quality -- --nocapture`. First table: the splice alone, the "new" sound equal to the old, so every difference is its own. Second: a saturator and a gain that change places in the live engine, against the engine playing either order throughout.

```
rate | material | largest step (x own) | level low / high dB | error dB
44100 | kick | 0.34 | -15.8 / 3.2 | -4.9
44100 | snare | 0.92 | -19.3 / 5.1 | 1.3
44100 | cymbal | 0.94 | -8.2 / 1.8 | 0.3
44100 | synth | 0.87 | -3.9 / 0.8 | -7.7
44100 | vocal | 0.98 | -2.9 / 3.6 | -7.8
44100 | reverb tail | 0.92 | -4.4 / 3.9 | 0.6
44100 | delay tail | 0.81 | -23.1 / 0.3 | -3.1
44100 | bass | 1.14 | -12.1 / 6.0 | -7.9
48000 | kick | 0.39 | -15.2 / 2.1 | -4.1
48000 | snare | 0.86 | -11.5 / 5.4 | 1.3
48000 | cymbal | 1.01 | -7.4 / 2.2 | 0.1
48000 | synth | 0.84 | -5.3 / 1.3 | -6.6
48000 | vocal | 0.96 | -3.7 / 3.8 | -8.3
48000 | reverb tail | 0.94 | -3.8 / 3.3 | 0.9
48000 | delay tail | 0.84 | -24.4 / 0.3 | -3.1
48000 | bass | 1.11 | -10.5 / 7.0 | -7.9
88200 | kick | 0.34 | -14.1 / 0.3 | -4.1
88200 | snare | 0.94 | -11.9 / 6.8 | 3.7
88200 | cymbal | 0.93 | -8.1 / 1.3 | 0.0
88200 | synth | 0.81 | -21.3 / 0.0 | -2.6
88200 | vocal | 0.94 | -15.3 / 3.7 | -3.3
88200 | reverb tail | 1.01 | -3.4 / 2.3 | 0.4
88200 | delay tail | 0.81 | -23.1 / 0.9 | -3.1
88200 | bass | 1.15 | -13.3 / 2.6 | -8.4
96000 | kick | 0.32 | -12.7 / 0.3 | -4.3
96000 | snare | 1.07 | -10.3 / 3.9 | 2.9
96000 | cymbal | 0.95 | -6.9 / 1.7 | -0.3
96000 | synth | 0.78 | -19.6 / 2.1 | -3.4
96000 | vocal | 0.96 | -15.6 / 2.7 | -3.2
96000 | reverb tail | 0.95 | -3.2 / 2.0 | 0.4
96000 | delay tail | 0.78 | -22.8 / 1.4 | -3.1
96000 | bass | 1.14 | -7.4 / 6.3 | -8.5
```

```
rate | material | orders differ dB | largest step (x larger of the two) | level low / high dB | settled
48000 | kick | 21.7 | 1.00 | 0.0 / 0.0 | 0.0000
48000 | snare | 16.3 | 1.00 | -0.7 / 0.0 | 0.0000
48000 | cymbal | 14.2 | 1.00 | -0.8 / 0.0 | 0.0000
48000 | synth | 19.5 | 1.00 | 0.0 / 0.0 | 0.0000
48000 | vocal | 19.9 | 1.00 | 0.0 / 0.0 | 0.0000
48000 | reverb tail | 10.5 | 1.00 | -3.6 / 0.0 | 0.0000
48000 | delay tail | 14.5 | 2.43 | -0.8 / 0.3 | 0.0000
48000 | bass | 26.3 | 1.00 | 0.0 / 0.0 | 0.0000
96000 | kick | 21.7 | 1.00 | 0.0 / 0.0 | 0.0000
96000 | snare | 16.3 | 1.00 | -1.5 / 0.0 | 0.0000
96000 | cymbal | 14.2 | 1.00 | -0.3 / 0.0 | 0.0000
96000 | synth | 19.5 | 1.00 | 0.0 / 0.0 | 0.0000
96000 | vocal | 19.9 | 1.00 | 0.0 / 0.0 | 0.0000
96000 | reverb tail | 10.3 | 0.97 | -1.9 / 0.0 | 0.0000
96000 | delay tail | 14.5 | 0.77 | -18.7 / 0.0 | 0.0000
96000 | bass | 26.3 | 1.00 | 0.0 / 0.0 | 0.0000
```

## Test results on record (audio engine stabilization, 2026-12-28)

Run on the uncommitted working tree of the local branch `seamless-reorder`, from `main` at `bee867f`. Linux x86_64 (2 CPUs) and Windows programs under Wine 9 (cross-built with rustc 1.91.1); **no run on real Windows or macOS, no audio or MIDI hardware, no third-party plug-in in these runs**.

| Run | Result |
|---|---|
| `xvfb-run -a cargo test --workspace --release --locked --no-fail-fast` | exit 0; 3325 passed, 0 failed, 4 ignored |
| the same without `--release`, with `CARGO_PROFILE_DEV_DEBUG=0 CARGO_INCREMENTAL=0` (no debug symbols, for disk space) | exit 0; 3325 passed, 0 failed, 4 ignored |
| `cargo fmt --all -- --check`, `cargo clippy --workspace --all-targets --locked -- -D warnings` | exit 0 |
| `cargo build --workspace --release --locked` | exit 0 |
| `cargo-1.91 build --workspace --release --locked` for `x86_64-pc-windows-gnu` (standard library from source) | exit 0; cross-build |
| `cargo-1.91 test --workspace --release --locked --no-fail-fast --lib --bins --tests` for that target, under Wine 9, Xvfb, `openbox`, virtual PulseAudio devices | exit 0; 3193 passed, 0 failed, 3 ignored; **not native Windows** |
| `cargo check -p yamaar-window -p yamaar-audio-io -p yamaar-midi-io --features check-foreign-backends --locked` | exit 0; type check only |
| `cargo-1.91 check --workspace --all-targets --locked -Zbuild-std` for `aarch64-apple-darwin` and `x86_64-apple-darwin` | exit 0; type check only, nothing linked or run |

New tests are in `order_and_release.rs`, `realtime_safety.rs`, `yamaar-audio-io/src/splice.rs`, `yamaar-engine/src/midi_out/tests.rs` and `yamaar-midi-io/src/devices/tests.rs`. No existing assertion was removed or weakened. Whether the transition is inaudible has not been judged by ear: the tests measure level and steps in the output samples.

## Test results on record (plug-in order, pedal and keys, 2026-12-28)

Run on `stabilize-order-notes` from `main` at `8c31087`. Linux x86_64 (rustc 1.100.1) and Windows programs under Wine 9 (cross-built with rustc 1.91.1); **no run on real Windows or macOS**.

| Run | Result |
|---|---|
| `xvfb-run -a cargo test --workspace --release --locked --no-fail-fast` | exit 0; 3308 passed, 0 failed, 4 ignored |
| the same without `--release`, with `CARGO_PROFILE_DEV_DEBUG=0` (no debug symbols, for disk space) | exit 0; 3308 passed, 0 failed, 4 ignored |
| `cargo fmt --all -- --check`, `cargo clippy --workspace --all-targets --locked -- -D warnings` | exit 0 |
| `cargo build --workspace --release --locked` | exit 0 |
| `cargo-1.91 build --workspace --release --locked` for `x86_64-pc-windows-gnu` (standard library from source) | exit 0; cross-build |
| `cargo-1.91 test --workspace --release --locked --no-fail-fast --lib --bins --tests` for that target, under Wine 9, Xvfb, `openbox`, virtual PulseAudio devices | exit 0; 3176 passed, 0 failed, 3 ignored; **not native Windows** |
| `cargo check -p yamaar-window -p yamaar-audio-io -p yamaar-midi-io --features check-foreign-backends --locked` | exit 0; type check only |
| `cargo-1.91 check --workspace --all-targets --locked -Zbuild-std` for `aarch64-apple-darwin` and `x86_64-apple-darwin` | exit 0; type check only, nothing linked or run |

New tests: `crates/yamaar-tests/tests/order_and_release.rs`, and tests in `yamaar-app/src/device_host.rs`, `yamaar-engine/src/midi_out/tests.rs`, `rt_lock_audit.rs` and `realtime_safety.rs`. No existing assertion was removed or weakened.

## Test results on record (final check before `main`, 2026-12-28)
Run on `one-project-no-copies`: commit `34dfb04` plus the changes of the commit that adds this section. Linux x86_64 and Windows programs under Wine 9; **no run on real Windows or macOS**.

| Run | Result |
|---|---|
| `xvfb-run -a cargo test --workspace --release --locked --no-fail-fast` | exit 0; 3280 passed, 0 failed, 4 ignored |
| the same without `--release` | exit 0; 3280 passed, 0 failed, 4 ignored |
| Windows programs under Wine 9, `cargo test --workspace --release --lib --bins --tests`, virtual PulseAudio devices, `openbox` per test program | exit 0; 3147 passed, 0 failed, 3 ignored |
| `cargo fmt --all -- --check`, `cargo clippy --workspace --all-targets --locked -- -D warnings` | exit 0 |
| release builds, Linux and Windows (MinGW) | exit 0 |
| macOS: `cargo check ... --features check-foreign-backends` | exit 0; type check only |

The ignored tests run installed third-party plug-ins and were not run. The intermittent `BadWindow` fault under Wine ([Known limitations](../status/KNOWN-LIMITATIONS.md)) did not show in this Windows run; it is not fixed.

## Test results on record (plug-ins through edits, loops and jumps, 2026-12-28)
Run on `stabilize-transitions` at commit `e5f33c4`; the commit that adds this section changes documentation only.

| Run | Result |
|---|---|
| `xvfb-run -a cargo test --workspace --release --locked --no-fail-fast` | exit 0; 3293 passed, 0 failed, 4 ignored |
| the same without `--release` | exit 0; 3293 passed, 0 failed, 4 ignored |
| Windows programs under Wine 9, `cargo test --workspace --release --lib --bins --tests`, virtual PulseAudio devices, `openbox` per test program | exit 0; 3161 passed, 0 failed, 3 ignored |
| `cargo fmt --all -- --check`, `cargo clippy --workspace --all-targets --locked -- -D warnings` | exit 0 |
| release builds, Linux and Windows (MinGW) | exit 0 |
| macOS: `cargo check ... --features check-foreign-backends` | exit 0 on the second run; type check only. The first run failed because a build folder was deleted while it ran (disk space) |
| `audio_everywhere.rs` under Wine, no window manager, the Wine desktop closed before each run | before the fix 6 of 14 runs failed with `BadWindow`; after it 0 of 30 |
| `desktop_survives.rs` under Wine | without the fix failed 3 of 3; with it passed 3 of 3 and in the complete suite |

Wine is not Windows, and a type check is not a macOS build. The ignored tests run installed third-party plug-ins and were not run. No real audio or MIDI device was used.

## Test results on record (audit fixes, 2026-12-27)
Run on `one-project-no-copies`: commit `972252c` plus the changes of the commit that adds this section.

| Run | Result |
|---|---|
| `xvfb-run -a cargo test --workspace --release --locked --no-fail-fast` | exit 0; 3276 passed, 0 failed, 4 ignored |
| the same without `--release` | exit 0; 3276 passed, 0 failed, 4 ignored (run before the folder fix in `drag_history_shell.rs`; that file passed again afterwards, 12/12 debug and release) |
| Windows programs under Wine 9, `cargo test --workspace --release --lib --bins --tests`, virtual PulseAudio devices, `openbox` per test program | exit 0; 3143 passed, 0 failed, 3 ignored |
| the same with one `openbox` for the whole run | 3141 passed, 2 failed (the folder fault in `drag_history_shell.rs`, fixed since, and the `BadWindow` case in [Known limitations](../status/KNOWN-LIMITATIONS.md)) |
| `cargo fmt --all -- --check`, `cargo clippy --workspace --all-targets -- -D warnings` | exit 0 |
| release builds, Linux and Windows (MinGW) | exit 0 |
| macOS: `cargo check ... --features check-foreign-backends` | exit 0; type check only |

## Test results on record (Windows version under Wine, 2026-12-26)

Built on Linux for `x86_64-pc-windows-gnu` (rustc 1.91.1, MinGW, standard library from source), run under Wine 9.0 with Xvfb. **This is not Windows.**

* `yamaar-gui --selftest`: 21 of 21 checks pass (before `synthesize` and `resize` were written for Win32: 14 failed).
* `yamaar render`: `song.json` byte for byte as on Linux; `song2.json` differs in 40 of 1,723,636 samples by 6e-8.
* The tests of all crates: 3132 different tests passed, 0 failed, 3 ignored. That is the last result of each test over several runs, **not one complete run**: the first run had 36 failures, all from the tests' surroundings (no compiler under Wine for the test plug-in, `/bin/sh` as a stand-in for a dialog, Unix paths, a missing locale) or from their time limits, and those programs were run again after the change. Ten programs that count allocations need `RUSTFLAGS=-Zhas-thread-local=yes` with this target; the audio callback allocates nothing there either. `layout_lock`, `recording_undo_shell` and `waveform_shell` were run as release builds, because the debug build is too slow for them there.
* Repeat with `scripts/windows_under_wine.sh`.

macOS, the same day: `cargo check --workspace --all-targets -Zbuild-std` for `aarch64-apple-darwin` and `x86_64-apple-darwin`, 0 errors, 0 warnings. Nothing was linked.

## Test results on record (Linux x86_64)

* 2026-12-26, rustc 1.100.0, 2 processors: `xvfb-run -a cargo test --workspace --locked --no-fail-fast`: **3267 passed, 0 failed, 4 ignored**, exit code 0. One complete run on the final source; `cargo fmt --check` and both Clippy gates pass.

* Workspace tests (Linux, `xvfb-run -a cargo test --workspace --no-fail-fast`): parallel runs A and B: 2181 passed, 0 failed, 1 ignored; serial run 1 (before the last harness fix): 1 failure; serial run 2 after the fix and the final full run of the Campaign 11.1 delivery: **2182 passed, 0 failed, 1 ignored** (2182 = 2181 + one regression test). Subsets: 740 headless GUI tests, 209 plug-in host tests. Workspace test time 413 s on 2 vCPUs.
* Campaign 11.1 root causes ([evidence/campaign-11-1/FAILURE_ROOT_CAUSE_REPORT.md](evidence/campaign-11-1/FAILURE_ROOT_CAUSE_REPORT.md)): two plug-in editor tests and later one app test failed because the X test harness chose a display Xvfb refused (stale lock files and sockets of killed servers); one `Handoff` test asserted a thread-scheduling outcome (its tear/reorder assertion is unchanged, a deterministic test was added). A full disk caused a separate linker crash. The report states no assertion was weakened, skipped or deleted. Two parallel and two serial runs are a small sample; **they do not prove the absence of flaky tests.**
* `cargo check -p yamaar-window -p yamaar-audio-io -p yamaar-midi-io --features check-foreign-backends` passes silently on Linux.
* Verified commands (run and observed): `yamaar-gui --write-sample-project`, `--studio-screenshot`, `--screenshot`, `--studio-selftest` (under Xvfb, "0 failed"), `yamaar devices`, `yamaar tone --device null`, `yamaar render`.

## Not verified anywhere

* Real audio hardware (playback, recording, device loss); real MIDI hardware.
* Any third-party VST3 plug-in.
* Any run on Windows itself; a macOS build, link or run; the macOS shared-memory runtime test.
* The CI claim in older documents ("GitHub workflow runs succeeded"): run IDs were cited, no logs exist here.
* `cargo audit` / `cargo deny` results (recorded historically in Campaign 11; not re-run).
* Pixel parity with the original JUCE application (not available to this project).
* Installers, signing, notarisation: nothing was ever produced.
* The documentation rebuild itself ran **no** cargo command that compiles or tests; it changed documentation only (see [../status/DOCUMENTATION-AUDIT.md](../status/DOCUMENTATION-AUDIT.md)).

## How to produce missing evidence

[EXTERNAL-VERIFICATION.md](EXTERNAL-VERIFICATION.md) and `scripts/verify_external.sh` / `.ps1`. Do not set `--audio-hardware-confirmed`, `--window-launch-confirmed` or `--third-party-vst3` unless a person actually did those steps.

## Other evidence documents

* [evidence/campaign-11-1/BENCHMARK_INVESTIGATION.md](evidence/campaign-11-1/BENCHMARK_INVESTIGATION.md): over-budget blocks (the raw per-run files were not part of the source tree).
* [evidence/campaign-11-1/SECURITY_CLOSURE_REPORT.md](evidence/campaign-11-1/SECURITY_CLOSURE_REPORT.md): S-5 (shared-memory sealing, ADR-0014/0015) and S-6 (Win32 re-entrancy) closure, at implementation and compile level only.
* [evidence/campaign-11-1/REMAINING_LIMITATIONS.md](evidence/campaign-11-1/REMAINING_LIMITATIONS.md).
