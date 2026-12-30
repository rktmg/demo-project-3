# External verification: Windows 10/11, macOS (Apple Silicon and Intel), real audio hardware, real VST3

Purpose: produce the evidence this environment cannot (it is a Linux container with no sound card, no GUI session on Windows/macOS and no third-party plug-in). **Follow the steps in order; send back the whole `evidence-*` folder unedited.** Nothing here has been run on Windows or macOS by the authors; the Linux behaviour of the same commands is shown under "Reference output (Linux)" so you can compare the shape of the result.

## 0. Prerequisites
| | macOS (12+) | Windows (10 22H2 / 11, x86_64) |
|---|---|---|
| Toolchain | `xcode-select --install`; `curl https://sh.rustup.rs -sSf \| sh` (stable, **>= the version in `rustc -V` of the evidence, currently 1.97**) | rustup-init.exe with the default MSVC host; Visual Studio Build Tools 2022 "Desktop development with C++" |
| Shell | Terminal (zsh/bash) | PowerShell |
| Disk | **>= 12 GB free** (debug + release builds; a full disk makes the linker crash with a bus error, seen on Linux) | same |
| Network | only to install the toolchain; builds need none (the workspace has no third-party crates) | same |
| Source | a clone of the repository, or the source archive you were given; note the commit (`git rev-parse HEAD`) or the archive's SHA-256 in the evidence | same |
Do not run anything as administrator. Close other heavy programs while the benchmark runs (section 5).

## 1. One-command evidence run
macOS: `scripts/verify_external.sh` (add `--quick` for ~10 minutes: fmt, build, S-5/S-6/Beat Station tests only).
Windows: `powershell -ExecutionPolicy Bypass -File scripts\verify_external.ps1` (`-Quick` likewise).
Output folder: `evidence-<os>-<arch>/` with one log per step, `SUMMARY.md`, `MANIFEST.txt` (SHA-256 of every log). The script exits 0 only if every step passed; a step it did not run is printed `SKIPPED`, never `PASS`.

**Expected on success:** `SUMMARY.md` lists every step as PASS and ends with `Failed steps: 0`. **This is the first native Windows/macOS build of this code base**: a compile or link error is a genuine defect; send the log (`02-build.log`) and stop.

## 2. What each level proves (so nobody over-reads the result)
| Level | How you get it | Proves | Does not prove |
|---|---|---|---|
| Cross-compilation check | already done on Linux (`check-<triple>.log`, Campaign 11/11.1) | the code type-checks for that target | linking, behaviour |
| Native build + link | step 02 | the toolchain on your machine builds and links the executables | that it runs |
| Application launch (headless) | `platform_report` ladder row 4 | `yamaar-gui --studio-screenshot` runs and writes a PNG | a window, input |
| Application launch (window) | section 3 below, by a person | a window opens and responds | audio |
| Runtime tests | step 08 | the shell, edit and engine logic pass on that OS | hardware |
| Hardware | section 4, by a person | real device behaviour | third-party plug-ins |

## 3. Window launch by a person (5 minutes)
1. `cargo run --release -p yamaar-app --bin yamaar-gui` (macOS or Windows; opens the Studio window).
2. Expected: a Studio window opens, the Beat Station tab (bottom zone) shows rows, scrolls with the wheel when more than ~7 channels exist (add channels with the "+" button), dragging the window across displays with different scaling keeps the layout sharp (S-6, Windows) and does not crash.
3. Record the result in `evidence-*/WINDOW.md` (what you did, what you saw, OS version, display scaling). If it passed, re-run `platform_report` with `--window-launch-confirmed` (see section 6) so the ladder says so.

## 4. Real audio hardware (needs a real interface; 20 minutes)
Run `target/release/yamaar devices` and save its output as `evidence-*/devices.txt`, then with the GUI:
| # | Action | Expected | Evidence |
|---|---|---|---|
| H1 | Play a project for 60 s | continuous sound, no repeated clicks; note any dropouts | note in HARDWARE.md |
| H2 | Record 30 s from an input | a take appears; it plays back | the saved project + take file size |
| H3 | **While playing, unplug the output device**, wait 5 s, plug it back | the app does not crash; it reports the loss; playback resumes (or can be restarted) without restarting the app | note + app's status text (screenshot) |
| H4 | **While recording, unplug the input device** | the part already recorded is preserved on disk and opens; app stays up | file size/length of the take |
| H5 | Settings > Audio on this system: open both boxes | the names and order of [AUDIO-DEVICES.md](../architecture/AUDIO-DEVICES.md), *What the boxes show*; every entry is a device that exists | screenshot + `devices.txt` |
| H6 | Choose each entry while a project plays; choose `No Input` | sound comes from the chosen device; playback goes on without an input | note |
| H7 | Choose devices, rate and buffer size, quit, start again; then once more with the chosen device unplugged | the same choice; the second time the status bar names the missing device and the default plays | screenshot |
| H8 | With `Default Output` chosen, change the system's default while playing | the sound moves; the page names the new device | note |
| H9 | macOS: with a USB interface or microphone (and, if there is one, a virtual device such as a loopback) connected, choose it for output and for input, record from it | it is listed after the built-in device under its own name, plays and records; the first recording asks for microphone access | screenshot + take |
| H10 | Windows: read the Driver box while each device plays; on a computer with Realtek audio look at both boxes | `wasapi`; `Speakers (Realtek (R) Audio)` and `Microphone (Realtek (R) Audio)` are first and are the Realtek devices | screenshot |
| H11 | Device tests, in the source folder. Windows and Linux: `cargo test -p yamaar-audio-io -- --nocapture`. macOS: `YAMAAR_TEST_INPUTS=1 cargo test -p yamaar-audio-io -- --nocapture` (without the variable no input is opened, so that no permission question appears) | all pass; the output lists this computer's devices. Silence is played on every output. Say which lines read `skipped` | log |
| H12 | Linux: once with the sound server and once without (`systemctl --user stop` its sockets and services), with two USB interfaces swapped between ports | every device once; the saved interface is found again (without a serial number: only on its old port) | `yamaar devices` output |
| H13 | **Two microphones connected.** Record from one and unplug it while recording | the recording stops, the status line names the disconnected input, the take is kept and holds nothing from the other microphone; no other input is shown as active | the take + screenshot |
| H14 | Monitor an audio track; choose the other input without touching the monitor switch | the new input is heard at once, the old one is not; the page's "Active input" names the new one | note |
| H15 | Choose another input while recording | the recording stops and says that the input was changed; the take is kept | the take + screenshot |
| H16 | Play, put the computer to sleep for a minute, wake it. Once with `Default Output`, once with a chosen device; Windows and macOS | the sound returns by itself on the same device. Windows: the transport goes on from where it was. Note the seconds of silence | note |
| H17 | Windows: while playing, change the device's default format (Sound settings > device > Advanced), then restart the "Windows Audio" service | as in H16 | note |
| H18 | macOS: while playing through a Bluetooth or USB device, switch it off; also `sudo killall coreaudiod` | the page never says "Running on" a device that is silent for more than a few seconds; an error appears or the sound returns | note + screenshot |
| H19 | Linux: stop the sound server, start the application, then start the server | with nothing playing, the page changes to the server's default within a few seconds; while playing nothing is interrupted | screenshot |
| H20 | Windows: with an input open, compare "Active input … (driver: …)" with the Driver box | normally `wasapi` in both; if one says `winmm`, note the device | screenshot |
| H21 | quit the app normally afterwards | exits; no leftover processes (`Get-Process yamaar*` / `pgrep yamaar`) | note |
Write each row's observed result in `evidence-*/HARDWARE.md`; then add `--audio-hardware-confirmed` to the `platform_report` command (section 6). **Only a person can set that flag.**

## 5. Real-time worst case (optional, 15 minutes, idle machine)
macOS/Linux: `YAMAAR_BENCH_OUT=bench-1.md cargo test --release -p yamaar-plugin-engine --test callback_bench -- --nocapture` ten times (Linux: run it once as is and once under `taskset -c <core>`; do **not** add `chrt -f 50`: the benchmark loop is ~100 % busy, and Linux real-time throttling then stops it for ~50 ms every second, a measurement artefact, see CAMPAIGN_11_1/BENCHMARK_INVESTIGATION.md). The report now lists every over-budget block with its context-switch / page-fault counters. Windows: same command from PowerShell with `$env:YAMAAR_BENCH_OUT`. Send all ten `bench-*.md`. Note: it times a test thread, not the sound-card callback.

## 6. platform_report (the formal evidence file)
`cargo run --release -p yamaar-tests --example platform_report -- evidence-<os>/platform_report [--window-launch-confirmed] [--audio-hardware-confirmed] [--third-party-vst3 "Plug-in Name"]`
It runs fmt, clippy, the release build, the whole test suite (twice more for the GUI and host subsets), the headless launch and (Linux with DISPLAY only) the window self-test, and writes `platform-evidence-<os>-<arch>.md` with the **verification ladder**; any level not proven by a log is printed `NOT VERIFIED`. Takes 20-40 minutes.

## 7. S-5 on macOS (the point of the whole exercise there)
`cargo test --release -p yamaar-shm --test protection -- --nocapture`
**Expected on macOS:** `macos_block_is_fixed_size_and_a_worker_open_sees_the_same_length ... ok`. If it fails with "the platform refused to fix the size; the file fallback was used", macOS did not refuse the shrink/grow probe (or reports a rounded `fstat` size): send `04-s5-shm.log`; the product stays safe in the sense that it reports `Protection::Unprotected`, but S-5 is then **not** closed on that macOS version.
Reference output (Linux, same file): `shm_names_fit_the_macos_limit_and_never_look_like_a_path ... ok`, `linux_block_reports_sealed_memfd_and_a_named_file_reports_unprotected ... ok`.

## 8. S-6 on Windows
Step 03 (`win32_reentrancy_audit`, 3 tests) is a **source audit**: it reads the text of `win32.rs` and passes on every OS, so it is **not** evidence that Windows runs correctly. The runtime evidence is section 3: drag the window between monitors with different DPI (and resize while dragging); expect no crash, no frozen window, and a correct new scale. Record it in WINDOW.md.

## 9. Plug-ins (macOS and Windows: none of this has ever run there)
1. The plug-in tests with our own fixtures, which compile one with your `rustc`:
   `cargo test -p yamaar-shm -p yamaar-plugin-host -p yamaar-plugin-sandbox -p yamaar-plugin-worker -p yamaar-plugin-engine --no-fail-fast`. Save the output as `plugins-fixtures.log`. The important ones: `yamaar-plugin-worker --test audio_everywhere` (blocks, settings, a render, the plug-in's window, a dialog of its own, a crash) and `--test crash_suite`. A few tests are for Linux only and do not appear.
   Then `cargo test -p yamaar-shm --test wake -- --nocapture` and note the line *there and back* and the version of the system: a median of a few microseconds to some tens says that the processes wake each other (Windows, macOS 14.4 and later); about 0.2 to 0.6 ms says that they poll (expected on macOS before 14.4, **a finding** on later ones). Expected on macOS from `--test protection`: the size is fixed (section 7).
2. Install a few real plug-ins (free ones are fine; on macOS VST3 **and** Audio Units; on Windows 64-bit VST3).
3. Build both programs (`cargo build --release -p yamaar-app -p yamaar-plugin-worker`), then `yamaar-plugin-scan --list` and `yamaar-plugin-scan --validate --force`. Save the output as `plugins-scan.log`: every plug-in that is not `ok` with its reason.
4. `YAMAAR_THIRD_PARTY_DIR=<folder with bundles> cargo test --release -p yamaar-plugin-engine --test third_party -- --ignored --nocapture` (VST3 and Audio Units alike; it needs at least one bundle). A plug-in that fails is a result, not something to edit away.
5. By hand in the application, for one effect and one instrument of each format: insert, play, open its window, turn a knob in it (the sound and the parameter panel follow), resize it if it can, close and open it again; save, quit, reopen and compare; freeze, bounce and export. Then end its worker (`pgrep yamaar-plugin-worker` and `kill -9`; Windows: Task Manager): the application must go on and **Reactivate** must bring it back.
6. In the plug-in's window open a dialog of its own (load a preset or a sample), leave it open for 10 seconds while the project plays, and press Save in the application. Expected: the sound goes on, the save ends after about 4 seconds with a note that the plug-in is busy, and after the dialog is closed everything works and a second save has no note.
7. macOS: note the processor use of the application and the worker while nothing plays, and once more after the application's windows have been covered for 5 minutes while a project plays (the sound must not start to break up). With an Audio Unit that plays notes itself (an arpeggiator or a sequencer of type `aumf` or `aumu` that sends MIDI): its notes have to arrive where the program sends plug-in notes. On Apple Silicon also try an Intel-only plug-in: it must be refused with that reason.
8. Write plug-in names, versions, vendors and results into `PLUGINS.md`; then use `platform_report ... --third-party-vst3 "Plug-in Name"`.

## 10. What to send back
The `evidence-<os>-<arch>/` folder, plus WINDOW.md / HARDWARE.md / PLUGINS.md if you did those parts, plus the exact OS version and (for audio) the interface model. Do not edit logs. A result that is not backed by a log or a written note will be recorded as NOT VERIFIED.

## 11. Verified here (Linux), for reference
`scripts/verify_external.sh --quick` was run on Linux; its `SUMMARY.md` is delivered as `evidence-Linux-x86_64-quick/`. The PowerShell script is syntax-unchecked (no PowerShell available) and may need adjustment.
