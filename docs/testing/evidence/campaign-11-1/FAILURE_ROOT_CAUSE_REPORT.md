# Campaign 11.1: root causes of the three Linux failures (and a fourth found while closing them)

Evidence logs (kept next to this file's delivery): `c11-failing-run.log` (the Campaign 11 failing run), `full-run-A.log`, `full-run-B.log`, `full-run-serial.log`, `full-run-serial-1-harness-stale-socket-failure.log`.

No assertion was weakened, skipped or deleted. Every fix changes either the test harness (how a display is chosen) or what a test *waits for*, and each has a regression test.

## The three failures in the Campaign 11 run
| # | Test | Message in the log |
|---|---|---|
| 1 | `yamaar-plugin-engine` `editor::in_process_editor_story` | `called Option::unwrap() on a None value` at `yamaar-test-x11/src/lib.rs:50` |
| 2 | `yamaar-plugin-engine` `editor::out_of_process_editor_story_and_a_killed_worker_takes_its_window_with_it` | same panic, same line |
| 3 | `yamaar-audio-io` `handoff::tests::a_fast_producer_and_a_slow_reader_never_tear_or_reorder_a_block` | `the reader saw only 98 blocks` at `handoff.rs:250` |

*Line numbers in the table (`lib.rs:50`, `handoff.rs:250`) are those of the failing run; the files changed afterwards, so the lines no longer match.*

*Documentation correction (2026-12-10 traceability audit): the original report labelled tests 1 and 2 as `yamaar-plugin-host` `editor_x11::…`. The two test functions are defined in `crates/yamaar-plugin-engine/tests/editor.rs`; the label above was corrected to match the source. The recorded log text itself was not changed.*

## Failures 1 and 2: the X server test harness chose a display that Xvfb refuses
- **Mechanism.** The harness picked a display number, started `Xvfb`, then waited up to 10 s for the socket `/tmp/.X11-unix/X<d>`. Earlier runs had killed Xvfb servers with SIGKILL, which leaves `/tmp/.X<d>-lock` behind. When the pid written in such a lock belongs to a *live, unrelated* process (pids are reused), Xvfb refuses the display ("Server is already active"), no socket ever appears, and the harness waited the full 10 s. Its retry loop then called `lock.take().unwrap()` on a guard it had already consumed, which is the `None` unwrap in the log. 497 stale locks had accumulated.
- **Why only some runs failed.** The display number was derived from the process id, so whether a run collided with a poisoned lock depended on the pid. Same code, different pid, different outcome. That is why the failures looked random and why they appeared only in the full parallel run (many test processes, many pids, many collisions).
- **Reproduction.** A test that poisons displays with the current process's own pid reproduces the 10 s wait and the panic on the old logic (written first, shown failing, then fixed).
- **Fix** (`crates/yamaar-test-x11`): the harness checks the lock (is the pid alive?) and the socket before starting a server, skips an unusable display immediately, detects an early Xvfb exit instead of waiting, holds the process-wide guard across all attempts, and stops its server with SIGTERM so Xvfb removes its own lock and socket. `editor_x11.rs` no longer carries a private copy of the harness.
- **Regression tests** (`crates/yamaar-test-x11/tests/display_selection.rs`): a live-pid lock is skipped, not waited for; a stopped server leaves no lock or socket.

## Failure 3: a test asserted a thread-scheduling outcome
- **Mechanism.** `a_fast_producer_and_a_slow_reader...` ran a producer pushing 20,000 blocks as fast as it could against a reader that sleeps. The handoff ring is a lock-free SPSC ring that, by design, **drops the oldest blocks when the reader falls behind** (the audio thread must never wait). How many blocks a slow reader sees is therefore decided by the OS scheduler, not by the code. The test asserted a minimum (`>= 100`), which holds on an idle machine and not when the machine is loaded.
- **Measurement** (distribution of "blocks seen" over repeated runs): idle machine 166 to 266; machine loaded by the parallel suite about 17,000 in some runs and 98 in the failing run. A value of 98 is a correct outcome of the ring's drop policy under that schedule, not a tear or a reorder.
- **What the test is for.** Its name is the real property: *never tear or reorder a block*. That assertion (every observed block is whole and in order) is unchanged and still checked on every block. What changed is the producer: after block 10,000 it hands over one block at a time and waits for the reader's progress counter, so the reader is guaranteed to see blocks regardless of scheduling.
- **Added deterministic test:** `a_reader_that_starts_after_the_producer_finished_gets_the_ring_and_every_other_sample_is_counted`: with no thread timing at all, exactly 256 samples are taken and `taken + dropped == 320000`.

## A fourth defect, found by the serial run in 11.1
- **Symptom.** In the first serial run (`full-run-serial-1-harness-stale-socket-failure.log`): `yamaar-app` `mixer_insert_workflow::a_hosted_plugin_goes_through_the_whole_insert_workflow` panicked "Xvfb could not be started (:560 is in use ...)".
- **Mechanism.** The 11.1 harness treated *any existing socket* `/tmp/.X11-unix/X<d>` as "display in use". 373 sockets of dead servers (left by earlier SIGKILLed runs on this machine) covered all 40 candidate displays, so none was tried although nothing was running there.
- **Fix.** A display is unusable only when its lock names a live process, or a socket exists with no lock at all (owner unknown). A lock whose process is dead is cleaned (lock and socket removed) before the new server starts, so a leftover socket cannot make the "server is up" check succeed too early.
- **Regression test:** `a_display_with_a_dead_servers_lock_and_socket_is_cleaned_and_used`. It was written against the fixed logic; by construction the previous code skipped such a display because of its socket (that is the failure above), and the test asserts the display is *used*.
- The final serial run was done with the stale files still present on the machine (370 sockets), i.e. under the condition that caused the failure.

## Controlled repeated runs (same machine, same disk state, `xvfb-run -a cargo test --workspace --no-fail-fast`)
| Run | Passed | Failed | Ignored | Exit |
|---|---|---|---|---|
| A (parallel) | 2181 | 0 | 1 | 0 |
| B (parallel) | 2181 | 0 | 1 | 0 |
| Serial 1 (`--test-threads=1`, before the stale-socket fix) | 2180 | 1 (`mixer_insert_workflow`, see above) | 1 | 101 |
| Serial 2 (`--test-threads=1`, after the fix; +1 regression test) | 2182 | 0 | 1 | 0 |

The one ignored test is the Windows/macOS-only or hardware-only test that is `#[ignore]` by design and is listed in `docs/testing/EXTERNAL-VERIFICATION.md`.

## What was not the cause (checked)
Ports (none used), temp directories (each test uses its own), global state other than `DISPLAY` (process-wide, handled by the guard), disk space and build cache (one earlier unrelated linker "bus error" came from a full disk and is documented; it is not one of these three failures).

## Honest limits
Two parallel runs and two serial runs are a small sample. They show no remaining failure; they do not prove that no flaky test exists. The Xvfb causes are proven by reproduction; the handoff cause by measurement of the distribution.
