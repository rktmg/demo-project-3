# Campaign 11.1: investigation of the over-budget audio blocks

Question from Campaign 11: in 10 runs of `callback_bench`, 5 of 40,000 blocks of the *4 tracks x 40 effects* scenario exceeded the 5333 us budget (256 frames at 48 kHz). Was each miss scheduling delay, CPU execution time, lock contention, OS interruption, engine overload or a measurement limitation?

Raw results (nothing removed): `bench-raw/unpinned-01..05.{md,log}`, `bench-raw/pinned-rt-01..05.{md,log}`, tallies in `bench-raw/summary.txt`. Machine: Firecracker micro-VM, 2 vCPU "Intel Xeon @ 2.30GHz", Linux 6.18, no sound card, otherwise idle during the runs (no other job; the runs were sequential). **This is a VM and a test thread, not a sound-card callback; do not read the numbers as a statement about real hardware.**

## What was added to measure the cause
For every block the benchmark now records, next to wall time and thread-CPU time, the change of `getrusage(RUSAGE_THREAD)`: involuntary context switches (`nivcsw`: the OS took the CPU away), voluntary switches (`nvcsw`: the thread blocked, which is what a contended lock or a wait would produce), minor and major page faults. It also records the host steal ticks from `/proc/stat` per scenario. Allocation counters were already there (0 allocations, 0 frees in the timed loop in every run). Every over-budget block is listed individually with its counters and a cause label in the report, so a miss is never summarised away.

## Conditions (all preserved)
| Condition | Runs | Command |
|---|---|---|
| Unpinned, normal priority | 5 | `YAMAAR_BENCH_OUT=... cargo test --release -p yamaar-plugin-engine --test callback_bench -- --nocapture` |
| Pinned to one vCPU + real-time priority | 5 | same binary under `taskset -c 1 chrt -f 50` |
Each run: 4000 timed blocks per scenario after 300 warm-up blocks. 5 runs = 20,000 blocks per scenario per condition.

## Results: over-budget blocks per scenario (of 20,000)
| Scenario | Unpinned | Pinned + SCHED_FIFO 50 |
|---|---|---|
| 32 audio tracks, built-in only | 0 | 0 |
| plug-in loaded (fixtures) | 0 | 0 |
| **4 tracks x 40 effects (160 effects)** | **1** | **9** |
| STRESS 1500 audio tracks (runs at ~72 % of budget on average) | 31 | 107 |
| STRESS 32 tracks x 40 effects (1280 effects) | 20,000 (all) | 20,000 (all) |

The last row is an **engine overload by design of the stress size** (231 % of budget: it needs about 12 ms per 5.3 ms block; every block is over budget, reported, never asserted). It is not a spike and it is not hidden.

## Attribution of every miss outside the overload scenario
Labels come from the per-block counters (see the raw `.md` files for each block).
| Cause | Evidence | Unpinned (all scenarios) | Pinned + RT |
|---|---|---|---|
| **Real-time throttling of the benchmark's own scheduling class** (measurement artefact) | wall 46 to 54 ms, CPU time 1.5 to 5 ms, `nivcsw` = 1, only under `chrt -f 50`, roughly one per second of run time; `/proc/sys/kernel/sched_rt_runtime_us` = 950000 per 1,000,000: Linux stops a real-time task that used 95 % of a second for the remaining 50 ms | 0 | 49 (8 in the 160-effect scenario) |
| Short preemption by another process | wall about 5.4 ms, `nivcsw` = 1 | 1 | 2 |
| **Time away from the CPU with no OS event** | CPU time well under wall time (for example wall 5654 us, CPU 3426 us), `nivcsw` = 0, `nvcsw` = 0 | 23 (one of them in the 160-effect scenario) | 40 (one in the 160-effect scenario) |
| **CPU time is the wall time** (the thread really ran that long) | CPU >= 80 % of wall, `nivcsw` = 0 | 8 | 25 |
| Lock contention / blocking in the engine | `nvcsw` > 0 on a miss | **0 in every run** | **0 in every run** |
| Page faults | minor/major faults > 0 on a miss | **0** | **0** |
| Allocation in the timed loop | counters | 0 | 0 |

## Conclusions, with their strength
1. **Not lock contention, not blocking, not allocation, not page faults.** On all 148 over-budget blocks outside the overload scenario, the thread made no voluntary switch, took no page fault and the loop made no allocation. Strong: it is a direct per-block measurement.
2. **The five Campaign 11 misses in the 160-effect scenario are not one phenomenon.** In 11.1, the 160-effect scenario had 1 miss in 20,000 blocks unpinned (CPU 3.4 ms, wall 5.7 ms, no OS event: time the guest cannot account for) and 9 under real-time pinning, of which 8 are the 50 ms real-time throttling above. **That artefact appeared only under `chrt -f 50`. Whether the Campaign 11 runs used real-time priority is not recorded in its logs, so the Campaign 11 "mostly descheduled" blocks cannot be attributed to it with certainty; they are consistent with either this artefact or the 1-in-20,000 "time away with no OS event" class.**
3. **Real-time throttling is a property of the measurement, not of the engine.** The benchmark calls `process` back to back, so the thread is about 100 % busy, which a real callback is not (a callback gets one block per 5.33 ms: about 28 % busy at 160 effects). A real sound-card callback would therefore not be throttled this way. Strength: strong (period ~1 s, length ~50 ms, only under SCHED_FIFO, matching the sysctl). **Consequence for the test procedure: use `taskset` without `chrt -f` on Linux, or lower the duty cycle; `docs/testing/EXTERNAL-VERIFICATION.md` was corrected accordingly.**
4. **"Time away from the CPU with no OS event"** (23 + 40 blocks, 1 of them in the 160-effect scenario) is consistent with the hypervisor taking the virtual CPU, which a guest cannot see (steal ticks recorded per scenario were 0 to 3). **It is not proven**: no host-side data exists here. Treat it as an unattributed measurement limitation of this VM, not as an engine finding.
5. **"CPU time = wall time" misses (33) are real compute**: they occur only in the 1500-track stress scenario, whose normal p99 is about 4.0 ms against a 5.33 ms budget, so a tail of 5.3 to 9 ms (consecutive blocks for example 1344 to 1348 in `pinned-rt-02`) means that scenario has little headroom. This *is* engine load, at a stress size three times the former track limit. Whether the longer blocks are the engine's data-dependent cost or the VM inflating CPU time cannot be separated here.
6. **The headline scenarios are clean.** 32 built-in tracks and the plug-in scenario: 0 misses in 40,000 blocks each. The 160-effect scenario: 1 miss in 20,000 under normal scheduling.

## Not done / limits
- No `perf`, no ftrace and no host access exist here, so a kernel or hypervisor cause for class 4 cannot be shown. Reproducing on bare-metal Linux, Windows and macOS is requested in `docs/testing/EXTERNAL-VERIFICATION.md` section 5 (ten runs, send all files).
- The benchmark times a test thread. It does not run on a real audio-device callback thread; no claim about hardware glitches follows from it.
- Ten runs are a small sample; the rates above (1 in 20,000, 9 in 20,000) have wide uncertainty.
- Nothing in the engine was changed on the strength of this investigation, because no engine defect was found.
