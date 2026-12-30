# Campaign 11.1: remaining limitations

1. **Windows and macOS were never built, linked or run.** Only type-checking passed (3 targets). `x86_64-pc-windows-gnu` was not checkable here. `verify_external.ps1` was never executed.
2. **S-5 and S-6 are closed at implementation, source-audit and compile level only.** The macOS-only runtime test has never run; the Win32 audit reads source text, it does not exercise the message pump.
3. **No real audio hardware and no third-party VST3 plug-in was tested** anywhere.
4. **Benchmark:** 148 over-budget blocks outside the deliberate overload scenario were attributed per block. No lock, page-fault or allocation cause was found. The 50 ms stalls under `chrt -f` are a measurement artefact. A group of misses (time away from the CPU with no OS event) is consistent with the hypervisor but unproven. The benchmark times a test thread on a 2-vCPU VM, not a sound-card callback; bare-metal numbers do not exist.
5. **Test hygiene:** the test suite leaves temporary directories in `/tmp` (about 174 MB per process for the plug-in worker tests, plus many small directories) and about 500 stale `/tmp/.X*-lock` files accumulated on this machine. They filled the disk twice. The X harness now copes with stale locks; the leaked test directories were not changed in this stabilization campaign (not a failure cause).
6. **Sample size:** two parallel and two serial full runs showed no remaining failure; that does not prove absence of flaky tests.
7. **Licence and VST3:** the project licence is still a placeholder (`LicenseRef-Proprietary`), by design not chosen. The VST3 SDK provenance has unresolved legal questions (`docs/legal/VST3-PROVENANCE.md`, `docs/legal/LICENSE-DECISION.md`); no legal conclusion is made.
8. **Disk quota:** a full disk makes the linker crash with a bus error; a build needs about 25 GB.
