# Plug-in hosting (VST3, LV2, Audio Units)

**Crates:** `yamaar-plugin-host`, `yamaar-plugin-sandbox`, `yamaar-plugin-worker`, `yamaar-shm`, `yamaar-plugin-engine`, `yamaar-test-plugins` (fixtures) · **Formats:** VST3 on Linux, Windows and macOS, LV2 on Linux, Audio Units (version 2) on macOS. CLAP, VST2, AAX and Audio Units version 3 are not supported; some were deliberately rejected (see [../legal/DEPENDENCIES.md](../legal/DEPENDENCIES.md)). All of it is Rust: no C, C++ or Objective-C source and no third-party crate; the systems' own libraries are called through declarations written here.

## Status at a glance

What was done, and how it was checked. "Emulated" is a Windows program run under Wine 9 on Linux: that is **not** Windows.

| | Linux VST3 | Linux LV2 | Windows VST3 | macOS VST3 | macOS AU |
|---|---|---|---|---|---|
| Implemented (find, load, run in a worker, parameters, MIDI in and out, state, window, renders, crash recovery) | yes | yes | yes | yes | yes |
| Compiled | natively | natively | cross: `x86_64-pc-windows-gnu` built and linked; `-msvc` type-checked | cross: type-checked for Apple Silicon and Intel, **never linked** | as VST3 |
| Unit and integration tests with our fixtures | yes | yes | the same tests, emulated | not run | host logic only, against a stand-in for Apple's framework (`src/au/fake.rs`), on Linux |
| Real third-party plug-ins | 36 bundles | 719 plug-ins | 14 DPF plug-ins built from source for Windows, emulated | none | none |
| Verified on the system itself | **yes** (headless, no sound card) | **yes** (headless, no sound card) | **no** | **no** | **no** |

`yamaar_core::plugin_formats` holds the same judgement as code (`Evidence`: `Native`, `Emulated`, `Compiled`). Where it is below `Native` the plug-in manager tells the user that hosting is experimental on that system. Raise a row only together with a record of the run below.

## Components

| Crate | Responsibility | Key symbols / files |
|---|---|---|
| `yamaar-plugin-host` | one plug-in of any format behind `HostedInstance` (`hosted.rs`), its window behind `EditorSource` / `EditorView` (`editor.rs`), and the three formats, each written from its published interface | shared: `hosted.rs`, `editor.rs`, `window/` (X11, Win32, Cocoa), `dl.rs`, `io.rs`, `scan.rs`, `state.rs`, `project_ref.rs`; `vst3/`; `lv2/` (`turtle.rs`, `bundle.rs`, `instance.rs`, `host.rs`, `settings.rs`, `ui.rs`); `au/` (`load.rs`, `instance.rs`, `midi_out.rs`, `view.rs`); `mac/`, `cf.rs` |
| `yamaar-plugin-sandbox` | the application's side of isolation: framed protocol, client, scan job, scan store | `protocol.rs` (frame magic `YPW1`, `VERSION` 3, `MAX_PAYLOAD` 1 MiB, CRC-32 in `crc.rs`), `build_id.rs` + `build.rs`, `client.rs` (`locate_worker`, `check_worker`), `scan.rs`, `store.rs`, `cli.rs`; binary `yamaar-plugin-scan` |
| `yamaar-plugin-worker` | child process that loads plug-in modules; speaks the protocol on stdin/stdout and shares audio through shared memory. **Crash isolation, not a security sandbox** | `src/main.rs`, `serve.rs`, `audio.rs`, `control.rs` (which thread does control work), `sys.rs` / `sys_windows.rs` |
| `yamaar-shm` | shared memory: `Mapping`, `Protection`, `shm_name`, `SHM_PREFIX`; the audio link layout in `link.rs` (magic `YAS1`, version 5, slot ring, command mailbox, heartbeat). Linux sealed `memfd`, macOS `shm_open` with fixed-size verification, Windows a named page-file section | `src/link.rs`, `map_unix.rs`, `map_windows.rs`, `map_other.rs` |
| `yamaar-plugin-engine` | connects hosted plug-ins to the mixer | `PluginRegistry` (`registry.rs`), `PluginManager` (`manager.rs`, scan/list/filter model for the UI), `PluginProcessor` trait and `LocalProcessor` (`processor.rs`, in-process), `RemoteProcessor` (`remote.rs`), `choose_backend` and `Backend` (`lib.rs`, `registry.rs`), `LiveProvider`/`OfflineProvider`; binary `yamaar-plugin-run` |
| `yamaar-test-plugins` | a fixture VST3 module and a fixture LV2 bundle (`lv2/`) written without any SDK; **not** third-party plug-ins | `crates/yamaar-test-plugins` |

## Formats and platforms

One table, `yamaar_core::plugin_formats`, says which formats exist on which system, how far each was checked, where bundles are and where a VST3 bundle keeps its module. The scanner's folders, the loader and the plug-in manager's text come from it, so the program cannot claim more than the table does.

| System | Format | Folders searched | Loaded by | Window |
|---|---|---|---|---|
| Linux | VST3 | `~/.vst3`, `/usr/lib/vst3`, `/usr/local/lib/vst3` | `dlopen`, `ModuleEntry` | X11 (XWayland on a Wayland desktop: UNVERIFIED) |
| Linux | LV2 | `~/.lv2`, `/usr/local/lib/lv2`, `/usr/lib/lv2`, `/usr/lib/<cpu>-linux-gnu/lv2`, `/usr/lib64/lv2`; `LV2_PATH` replaces them | `dlopen`, `lv2_descriptor` or `lv2_lib_descriptor` | X11 (`ui:X11UI`) |
| Windows | VST3 | `%LOCALAPPDATA%\Programs\Common\VST3`, `%CommonProgramFiles%\VST3` | `LoadLibraryExW`, `InitDll` | `HWND` |
| macOS | VST3 | `~/Library/Audio/Plug-Ins/VST3`, `/Library/Audio/Plug-Ins/VST3` | `CFBundle`, `bundleEntry` | `NSView` |
| macOS | AU | `~/Library/Audio/Plug-Ins/Components`, `/Library/Audio/Plug-Ins/Components` | `CFBundle` and the factory function its `Info.plist` names | the unit's Cocoa view |

`YAMAAR_VST3_FOLDERS`, `YAMAAR_LV2_FOLDERS` and `YAMAAR_AU_FOLDERS` replace the folders: as soon as one of them is set, only the folders named in them are searched, for bundles of every format of the system. Set but empty means none.

A module built for another processor or system is refused in words (its header is read first): an Intel-only plug-in in an Apple Silicon program, a 32-bit DLL. Such plug-ins are not bridged.

**One id for all.** A plug-in is named by 16 bytes, written as 32 hex digits in the scan list and in projects. VST3: the class id, in the same byte order on every system (Windows modules store it as a GUID; it is turned around where it enters and leaves a module), so a project finds the same plug-in on another system. LV2: the FNV-1a-128 hash of the plug-in's URI. AU: type, subtype and manufacturer. The project also stores the format (`plugin.format`: `VST3`, `LV2`, `AU`).

**Which thread.** Linux: the worker's one thread runs audio and control work in turn, a window has a thread of its own. Windows and macOS: plug-ins expect to be controlled on the thread that loaded them, with a message loop, so the worker's main thread does the control work, the window and the messages, and a second thread runs the audio (`control.rs`). For a control call the plug-in is moved to the main thread and back; it is never used by two threads at once. The main thread can be away for minutes: a plug-in's own file dialog runs a message loop of its own there. So the audio thread first asks whether it is free (`Control::reach`) and goes on with the audio until it is. A command that cannot begin in time (1 s; 4 s for a save; 10 s for loading settings or opening a window, always less than the application's own limit) is answered with "the plug-in is busy". The application then neither waits nor ends the worker: a save writes the settings last read, with a note, and a value set meanwhile is heard at once and shown in the plug-in's window later. `yamaar-plugin-worker/tests/audio_everywhere.rs` runs both arrangements on Linux.

### LV2

A bundle is listed from its text files (`manifest.ttl` and what it refers to, read by our own Turtle reader); no code of it runs for that. Before an instance is made the description is checked, and what this host cannot do is refused with the reason, which the plug-in manager shows:

* it requires a feature the host does not have (named by its URI);
* it has no audio output, or more than two main inputs or outputs (side chains and ports marked optional do not count);
* it has a CV port or another port type this host does not know, and that port is not optional.

Supported: control ports as parameters (lists, switches, whole numbers, logarithmic ranges, units, meters), automation inside a block (the block is cut at the points, rounded down to 32 frames), MIDI and `time:Position` in atom sequences, MIDI out, one side chain, `urid`, `options`, `worker` (live: a thread of its own; in a render: within the block, so renders repeat exactly), `state` with URIs written as text, default state, latency, free-wheeling. Windows: `ui:X11UI` with `instance-access`, `data-access`, `portMap`, `resize` and `idleInterface`; Gtk and Qt windows are refused with a sentence and the plug-in works without one.

Not supported: presets of a bundle are not listed; `state:makePath` (a plug-in that wants to store files next to the project); `lv2:isLive`; dynamic manifests. A path in a plug-in's settings stays absolute. LV2 has no way to say how long a plug-in rings on: 2 seconds are rendered after the last clip.

### Windows

The two processes share a named section of the page file (its size cannot be changed by either side) and wake each other with named events, because `WaitOnAddress` works inside one process only. The worker puts itself into a job that ends everything in it when the worker ends, watches the application's process, shows no error dialogs, and leaves at once with the exception's code when a plug-in crashes, so the application can say `exception 0xC0000005`. The program is 64-bit; so must the plug-ins be.

### macOS

Written against Apple's published headers and **never run**. What is likely to need work on a real Mac:

* the processes wake each other with `os_sync_wait_on_address_with_timeout` and `os_sync_wake_by_address_all` (macOS 14.4 and later, looked up at run time, with the flag for shared memory). On older systems, or if a call fails, the waiter looks every 0.2 ms instead, which costs processor time. `yamaar-shm/tests/wake.rs` prints how long a wake between two processes takes;
* the shared block is a multiple of 16 KiB, because macOS rounds the size of a shared-memory object up to its page and both sides insist on the exact size. (Before that was taken into account the size check failed on every Mac and the block would have been a plain file, which works but can be shrunk by the worker.);
* the worker tells macOS that it is at work (`beginActivityWithOptions`), or a program without a window could be slowed down to save power, and gives its audio thread the highest ordinary priority class;
* a signed program needs entitlements on the **worker**: [../development/RELEASE-PROCESS.md](../development/RELEASE-PROCESS.md);
* an Audio Unit is made from exactly the bundle the scan found, by registering its factory function in the worker; bundles without `AudioComponents` in their `Info.plist` (before Mac OS X 10.6) and version 3 units are refused or not found;
* a unit without a Cocoa view has no window; the application's own controls show its parameters;
* notes a unit plays itself arrive through `kAudioUnitProperty_MIDIOutputCallback` (`au/midi_out.rs`): the unit calls the host during a render with MIDI packets timed in frames after the start of that render. All its outputs are taken together; system messages are counted and not passed on; a block hands over at most 1024 messages. Units that offer only the newer event-list form of MIDI 2.0 (`kAudioUnitProperty_MIDIOutputEventListCallback`) give nothing, and pure MIDI processors (type `aumi`, no audio) are not listed.

## Backend choice

`choose_backend` (`crates/yamaar-plugin-engine/src/lib.rs`, decision in `backend_for`): `YAMAAR_PLUGIN_BACKEND=inprocess` forces in-process - the user asking for it is the only way third-party code runs inside the application. Otherwise `find_worker` locates the worker and starts it once without a plug-in to check it. If that fails the backend is `Backend::Unavailable` and **no plug-in is loaded at all, for playback or for a render**: every instance is refused with the reason, which the plug-in manager, the mixer strip and the Device tab show and which ends a render. A registry nobody chose a backend for is `Unavailable` too. If a worker cannot start for one plug-in, that plug-in fails with an error. There is no silent fallback anywhere; `yamaar-plugin-run` makes the same choice.

### Is the worker the right one?

The two programs must come from the same source. `yamaar-plugin-sandbox/build.rs` hashes the source files and manifests of every crate the worker is made of (`core`, `midi`, `plugin-host`, `plugin-sandbox`, `plugin-worker`, `shm`) with the version and the target into `WORKER_BUILD_ID`. Both programs link that crate, so there is one number, nobody has to raise it by hand, and editing any of those files changes it (`dependency_guard.rs` fails when the worker gains a crate the hash does not cover). The worker says its identity in the hello; for audio the application writes its own into the link **before** the worker starts and the worker compares it **before it loads the plug-in**. A mismatch either way is refused with "Build both together". The protocol and link versions are checked as before, so a worker from before the identity existed is refused by the frame or link header.

It is an identity of source, not of the compiler: a debug worker beside a release application is accepted, which is intended.

**Finding the worker.** `YAMAAR_PLUGIN_WORKER` if set, used as given; otherwise, relative to the running program (links are resolved): the same folder, then `../libexec/yamaarstudio/`, then `../lib/yamaarstudio/`. `PATH` is not searched. `check_worker` tells apart: the path does not exist, it is not a program, it cannot be started, it is not our worker, it is from another build. The plug-in manager looks again when its page is opened and when a scan is asked for, so a worker built meanwhile is used without a restart.

## Data flow of a hosted plug-in

1. Scan: `yamaar-plugin-scan` (or the Plug-in Manager in the GUI) asks the worker to load each module; results go to the scan store in the configuration directory (`YAMAAR_CONFIG_DIR` overrides it).
2. The project stores a reference (`project_ref.rs`) plus the plug-in's saved state; `ProjectCommand::AddHostedEffect` adds it.
3. `PluginRegistry` creates a `PluginProcessor`; the engine builds `HostedFx` objects; a project with hosted plug-ins is built on the calling thread (instances are created on the control thread).
4. Live audio: the audio half of the link (`RemoteProcessor`) puts each block in a slot of the ring and takes the finished ones; it never waits. If the worker is late the missing frames are silence and `underruns` counts them; if the ring is full the block is not sent, waiting parameter values stay waiting, and a note-off that was in it is made up for by releasing all notes with the next block. Latency feeds `pdc.rs`.
5. Everything else - saving, reading values, the editor, watching the worker - goes through the control half (`RemoteControl`, seen by the registry as `RemoteHandle` through `PluginEntry::with_control`), which has a lock of its own. The instance is not taken from the audio thread for it. In-process hosting has no such half: there, control work holds the instance and a block may pass dry, as before.
6. Transport stop and seek call `reset` on the audio thread. It sends nothing and waits for nothing: the request travels in the next block (`SlotMeta::reset`), and what was sent before it is not played.
7. The plug-in's own changes (a knob in its window) reach the application through a small ring in the link that the worker empties into whether or not audio is processed; `PluginRegistry::service` reads it.

### Saving

`PluginRegistry::capture_state` runs inside `ProjectManager::maintain` before the file is written. A parameter value may be in three places at that moment, and the order of `RemoteControl::save` covers them: still waiting in the application (sent now, as commands), just taken by the audio thread (the block is waited for, a few microseconds), or in a block on its way (the worker answers a command only after every block sent before it). A plug-in takes values only inside `process`; while blocks flow the worker lets the next one carry them (it holds the save back for at most 150 ms), and only when none do does it run one frame of silence itself. `EntryReport::parameter_flushes` counts those frames: 0 while playing. (VST3 reserves `numSamples = 0` for this; none of the 36 third-party plug-ins tried applied a parameter from such a call, all of them applied it from one frame.) In-process the earlier scheme stays: a wait of at most 60 ms for the audio thread, then the one frame.

A plug-in that is out of order is never asked. The settings last read from it are written, and a note says when changes made after that are missing.

**Auto-save** copies the project and calls `capture_changed` on the copy when a recovery copy is due, so recovery copies hold the plug-ins' settings; plug-ins in which nothing changed are not asked. The copy made when another project replaces an unsaved one does the same. Neither counts as a save.

**Unsaved changes.** A parameter changed in the panel or by the plug-in itself marks the project as unsaved. Read-only parameters (meters) do not. A plug-in's "my values changed" without details counts only while its window is open, because plug-ins also say it about settings the host has just given them.

**Another project.** Track and effect numbers start at 1 in every project. `PluginRegistry::new_project` ends the claim of the old project's instances and kept settings, so they cannot turn up in the new one; the old instances end with the renderer that still plays them.

### Renders

`OfflineProvider` makes new instances for each renderer, each in a worker of its own started with the `offline` flag (the plug-in is told so). There is no pipeline delay, and `process` waits for each block. So a render is sample for sample what the in-process one was, and the same every time.

* The wait ends when the worker ends, after 20 s for one block (`with_block_timeout`), or when the render is cancelled (`with_cancel`; the shell passes the render's own cancel). The worker is then ended with everything it started.
* `PluginProvider::failure` tells the render that a plug-in could not be started, was lost, or kept giving audio that is not a number. `run_export_with`, `run_stem_export_with` and `render_project_with` ask after building and after every block, and end with that text. **Nothing is written**; the bundle becomes a suspect (not after a cancel). A second try is refused until the plug-in is scanned again, instead of rendering without it.
* A plug-in that is not installed, not scanned, or was a suspect before the program started is left out with a warning, as before. Freeze and bounce now show the first warning.
* The wait is on a render thread, never on the audio thread, and the live instances are other processes.

### Scan list

Every writer changes `plugin-scan.json` through `Store::update`: read, change, write, while holding `plugin-scan.json.lock`, so two programs sharing a settings folder keep each other's entries. A scan writes the result (`status`, `detail`, fingerprint, classes) through `Store::put_scan`; the live host writes `inUse` through `Store::set_in_use`, and `status` only to record or undo a crash of that one bundle. `inUse` counts instances: the crash of one does not free the bundle while another runs. An `inUse` left set at the next start is a suspect.

Each plug-in of a bundle is checked by itself. One that crashes is listed as failed and the rest is checked in a new worker; the bundle is a suspect only when none passes, when eight crash, or when the worker hangs or misbehaves.

### Scanning while plug-ins are loaded

A plug-in that runs in a worker is scanned like any other: the scan uses a worker of its own. (With in-process hosting, loaded bundles are still skipped.) When the scan is done `PluginRegistry::after_scan` decides, and only marks; the rebuild that follows carries it out by making the new instance first, from the old one's settings, while the old one plays until the new renderer takes over:

| Loaded plug-in | After the scan |
|---|---|
| running, files unchanged | not touched: same worker, same sound |
| running, files replaced on disk, passed | new instance from the new files |
| running, did not pass | left running; the page says so |
| stopped after a crash, passed | new instance with the last settings and the changes made after them |
| stopped, did not pass | stays stopped |

If the new instance cannot be made, a running old one is kept.

### When a worker goes down

`PluginRegistry::service` notices it (the process ended, or its heartbeat stood still for 2 s), takes the instance out of the signal path and records the bundle as `crashed` with the reason. Only that bundle's entry changes. A crash while a plug-in is being loaded is recorded too, so it is tried once and not at every edit. **Reactivate** always starts a new process, restores the last settings and the later changes, and undoes the record; if that does not work the instance stays stopped and can be tried again. A worker ends itself, with its process group, when the application is gone or told it to stop and the plug-in does not return.

While nothing plays the window wakes twice a second when plug-ins are loaded, and 20 times a second while a plug-in window is open, so a crash or an edit is noticed.

## Where a real plug-in could disagree with the host (source reading, UNVERIFIED)

The host and the fixture plug-in were written from the same reading of the interface, so a shared misreading would pass every fixture test. Read from the code, not from running real plug-ins:

| Point | What the host does | Risk |
|---|---|---|
| Reference counts | interface pointers are held in a `ComPtr` that releases once on drop; the fixture counts live objects and tests expect 0 left | a plug-in returning interfaces with unusual counting |
| Call order | `initialize`, connect component/controller, `setBusArrangements`, `setupProcessing`, `activateBus`, `setActive`, `setProcessing` (the fixture counts violations) | stricter real plug-ins |
| Buses | stereo requested on every bus, the reported arrangement is accepted; main buses always mono/stereo; a side-chain input only if activated; a 5.1 auxiliary bus stays off | plug-ins expecting a default-active key bus |
| Side-chain | the first auxiliary audio input is activated when the project effect names a key track | a plug-in without it gets a warning and no key |
| Events | note on/off with ids, legacy MIDI CC; controllers through `IMidiMapping` | `kNoteExpression*` and `IMidiLearn` are **not implemented** |
| Parameters | `IEditController` list, queue-based changes, program names from parameter strings | `IUnitInfo` program lists are **not used** |
| State | `IBStream` host object, component and controller state, large states chunked | non-standard stream seek patterns untested |
| Editor | X11 `IPlugView` with `IPlugFrame` and `IRunLoop`; `HWND` and `NSView` with the worker's message loop | real Windows and macOS views untested on those systems |
| Threading | processing on the audio thread (or the worker), controller on the control thread | plug-ins needing the main thread for some calls |

Procedure to test a real plug-in (the owner runs it; loading a plug-in **executes its code**): `YAMAAR_THIRD_PARTY_VST3=/path/to/Some.vst3 cargo test -p yamaar-plugin-host --test third_party -- --ignored --nocapture`. For every audio-module class it creates an instance, prepares at 48 kHz / 512, runs 40 blocks (a tone for effects, a note for instruments), checks that output is finite and that no block had to be silenced, saves and restores state. A normal `cargo test` reports it as ignored, never as passed. Record the result with plug-in name, vendor, version and date; a failure is information, do not edit the test to pass.

### Recorded third-party runs

2026-12-23, Linux x86_64 (Ubuntu 24.04, headless, Xvfb, no audio device), after LV2 and Windows were added.

**VST3**, the same 36 bundles through the engine, as below: 35 pass every step, `ZamEQ2` is refused, as before.

**LV2 through the engine** (`YAMAAR_THIRD_PARTY_DIR=/usr/lib/lv2`, the 17 plug-ins of `zam-plugins`): scan and validation in a worker, live audio in a worker, a parameter saved and restored, a render, the worker killed and Reactivate: 16 pass, `ZamEQ2` is refused for the same reason as its VST3 build. The same with 11 other bundles that hold 147 plug-ins (among them swh, Calf, mda, Invada, Carla, Geonkick): 114 pass every step, 33 are refused by validation with a reason, none fails. An earlier run with 279 plug-ins of other packages again: 181 pass, 98 refused (most of them for what the host does not have).

**LV2 through the host** (`lv2_third_party.rs`): 719 plug-ins from 31 distribution packages (among them LSP, Calf, x42, Guitarix, swh, mda, DPF, Invada, eq10q, Dragonfly), each in a process of its own: blocks of two sizes, notes, automation, a value set while nothing plays, saved and read by a second instance made for a render.

| | |
|---|---|
| pass | 587 |
| refused before any code of theirs ran, with the reason | 123 (64 without an audio output, 33 with more than two channels, 24 with CV ports, 2 that need `isLive`) |
| broken as packaged; other LV2 hosts cannot load them either | 7: `mbeq` and `pitch_scale` of swh do not name the library they use (`libfftw3f`; with it loaded beforehand both pass), 3 of `so-synth` want `__powf_finite`, which the C library no longer has, 2 of Rubber Band (R3) are not in their library under the name their description gives |
| crash by a fault of their own | 2: `Calf Wavetable` 0.90.3 and `padthv1` |

The first complete run of 2026-12-23 had 2 failures and 7 that did not load. What they were:

* **Calf Wavetable**: `sample_ctr` in Calf's `synth.h` is never given a first value, so the plug-in writes outside its memory whenever the memory it gets is not zero. (An earlier note here blamed notes that begin inside a block; that was a coincidence.) A small C host written for the purpose crashes with it in the same way; Calf's current source sets the variable. The host keeps refusing it: "it crashed while it was checked".
* **padthv1**: its own background thread uses an object that is already gone when the plug-in is closed. The C host crashes in 12 of 12 tries.
* **Geonkick Single**: this host's fault. It takes a null handle in a feature for "no such feature"; the handles are not null any more, and it passes.
* **Carla's Audio Gain**: this host's fault. It answers "error" when it is asked to save and has nothing to save; that is passed over now where nothing can be lost.
* `synthv1`, `padthv1`, `samplv1` and `drumkv1` need Qt 6, avldrums its sound fonts: not installed on that machine. With them there they load.

Of a part of them (279 plug-ins, all but LSP, Calf, Guitarix and swh) the windows were opened under Xvfb while audio ran: 35 X11 windows opened, ran and closed; `ProM` ended its process; the others have a Gtk or Qt window, which is refused, or none. The first run of this found a real fault: x42 plug-ins crashed after their window closed, because the window's library was unloaded while GLib still had work for the end of the thread. Libraries of LV2 plug-ins now stay loaded.

**Windows VST3, emulated** (Wine 9.0 on the same machine): 14 plug-ins of `dpf-plugins` 1.7 built from Ubuntu's source package with MinGW, through the Windows build of the engine and the worker, the same steps as above: 14 pass. Live, 13 give the same signal energy as their Linux builds; `Kars` differs because it starts its string with the C library's `rand()`. The Windows build of the plug-in crates' own tests ran completely four times in a row, twice of them on the final source: 354 passed, 0 failed each time. No window of theirs was opened there, and nothing was run on Windows.

2026-12-23, same machine and the same 36 bundles, through the engine: `YAMAAR_THIRD_PARTY_DIR=/usr/lib/vst3 cargo test -p yamaar-plugin-engine --test third_party -- --ignored --nocapture`. For each class: scan and validation in a worker, a live instance in a worker with audio (a note for the 2 instruments), one parameter changed, saved and read back from a new instance, a render, the worker killed and the plug-in reactivated.

* **35 of 36 passed every step.** 3 of them (`ProM`, `ZamAutoSat`, `ZamPhono`) have no continuous parameter, so that step did not apply.
* `ZamEQ2` was refused by validation (its output is not a number; the LADSPA build of the same plug-in does the same outside this host).
* Not covered: plug-in windows, listening, real audio hardware, plug-ins not built on DPF.


2026-12-22, Linux x86_64 (Ubuntu 24.04, headless, Xvfb, no audio device). 36 VST3 bundles from the distribution packages `dragonfly-reverb-vst3` 3.2.10-3build1, `zam-plugins` 4.2+ds-1build1 and `dpf-plugins-vst3` 1.7+ds-2build3. All are built on the same plug-in framework (DPF), so this says little about other frameworks.

* `third_party.rs`: 35 pass, 1 fails (`ZamEQ2`: the output is not a number; the LADSPA build of the same plug-in does the same outside this host).
* Scan with validation through the worker: 35 validated, `ZamEQ2` refused.
* Out-of-process processing and a state save / restore: the 35 validated plug-ins ran; the 2 instruments answered a note.
* Same day, a temporary probe (not in the repository), out of process: change one parameter, save the project, reload it in a new registry. With no audio processed in between, the change was lost for every plug-in tried (0 of 32) before the fix described under *Data flow*, and kept by all 32 after it. 3 of the 35 had no suitable parameter.
* The editor open call succeeded for 30 of 35 under Xvfb; 5 report that they have no editor. Nothing was looked at, clicked, resized or closed by a person.
* Not tried: editor drawing and interaction, the application's own window and project files, real hardware.

**Still needed to verify plug-ins for real** (none of this follows from the fixtures):

1. On a real X11 desktop, open editors in the application: drawing, knob changes reaching the sound and the parameter sliders, resize, close and reopen, closing the project or killing the worker with an editor open.
2. Change parameters from the editor and from the sliders, both while playing on a real device and while stopped; save, quit, reopen, and compare sound and values. Include autosave and the unsaved-changes prompt.
3. Repeat with plug-ins not built on DPF, including commercial ones.
4. Windows: the test suite and real plug-ins on Windows itself. macOS: everything. The steps are in [../testing/EXTERNAL-VERIFICATION.md](../testing/EXTERNAL-VERIFICATION.md).

**A blank refused state is accepted.** A plug-in with nothing to save may write a component state of one zero byte and then refuse to read it (`ProM`, `ZamAutoSat`). The host ignores that one refusal. Any other refused state is still an error.

## Out-of-process design notes

The out-of-process path (now implemented) follows the original plan: a shared memory block with two lock-free rings; the audio thread never blocks (pipelined fixed-size FIFO; the added delay is constant and reported as latency so delay compensation covers it; a late worker means silence and an under-run count, never an in-process fallback); control through a shared-memory mailbox; crash and hang detection by a heartbeat counter; restart with the last saved state. Where the old plan and the source differ, the source is right (for example control commands use the mailbox).

## Debugging

| Problem | What to do |
|---|---|
| plug-in not listed | Settings > Plugin management lists bundles that crashed, hung or could not be loaded under Problems; **Rescan All** tries them again (also after an update of this program, since a failed validation is kept until then). From a terminal: `yamaar-plugin-scan --list`, then `--validate --force`; crashed bundles are skipped until `--rescan-suspects` |
| a render ends with "A plug-in failed" | the text names the plug-in, its track and what happened; nothing was written. **Rescan All**, then render again; if it fails again, bypass or remove the plug-in |
| "No plug-in can be scanned or loaded" | `yamaar-plugin-worker` was not found. `cargo build -p yamaar-app` alone does not build it: `cargo build --release -p yamaar-app -p yamaar-plugin-worker`, or set `YAMAAR_PLUGIN_WORKER`. Plug-ins are not run inside the application instead; `YAMAAR_PLUGIN_BACKEND=inprocess` does that when you ask for it |
| "does not match this program" / "is from another build" / "is not a YamAarStudio plug-in worker" | the worker beside the program, or the one `YAMAAR_PLUGIN_WORKER` names, came from other source: `cargo build --release -p yamaar-app -p yamaar-plugin-worker` |
| a plug-in is suspect after a crash | its worker went down while it was in use. **Reactivate** it in the Device tab, or **Rescan All** in the plug-in manager |
| a save says "the plug-in is busy" | a dialog of the plug-in's own is open (Windows, macOS), or its window is still opening. Close it and save again; the settings last read were saved |
| silence or glitches from a plug-in | the PluginManager shows per-plug-in status; run `crates/yamaar-plugin-engine/tests/remote_rt.rs` to see worker behaviour; `YAMAAR_LOG=debug` |
| editor does not open | Linux needs an X11 display (`DISPLAY`); an LV2 plug-in with a Gtk or Qt window only has none here, and the message says so; `crates/yamaar-plugin-host/tests/editor_x11.rs` needs Xvfb |
| an LV2 plug-in is listed but cannot be used | the text beside it says what it needs that the host does not have (see *LV2*) |

## Tests

`cargo test -p yamaar-plugin-host -p yamaar-plugin-sandbox -p yamaar-shm -p yamaar-plugin-engine`. Crash isolation of renders: `yamaar-plugin-engine/tests/offline_isolation.rs`. Saving, control, crashes, scanning and project changes with loaded plug-ins: `live_lifecycle.rs`; through the shell: `yamaar-app/tests/plugin_session.rs`, `plugin_worker_problem.rs`. The worker program itself: `yamaar-plugin-worker/tests/audio_everywhere.rs` (every system) and `audio_mode.rs`. Waking the other process: `yamaar-shm/tests/wake.rs`. LV2: `yamaar-plugin-host/tests/lv2_instance.rs`, `yamaar-plugin-engine/tests/lv2.rs`, a whole session with an LV2 and a VST3 plug-in in `yamaar-app/tests/lv2_session.rs`. Audio Units: the unit tests in `yamaar-plugin-host/src/au/fake.rs` and `midi_out.rs`. Hostile-input tests: `yamaar-plugin-engine/tests/hostile_ipc.rs`, `yamaar-shm/tests/hostile.rs`, `truncate.rs`, `protection.rs`. Real-time: `rt_safety.rs`, `rt_soak.rs`, `remote_rt.rs`. Benchmark: `callback_bench.rs` (see [../development/PERFORMANCE.md](../development/PERFORMANCE.md)).

**The Windows build under Wine.** The tests find the fixture and the worker through two variables, because no compiler runs there:

```
rustc --crate-type cdylib --edition 2021 -O --target x86_64-pc-windows-gnu -C linker=x86_64-w64-mingw32-gcc \
      --cfg yamaar_variants -A warnings -o /tmp/fixture.dll crates/yamaar-test-plugins/src/lib.rs
export CARGO_TARGET_X86_64_PC_WINDOWS_GNU_LINKER=x86_64-w64-mingw32-gcc CARGO_TARGET_X86_64_PC_WINDOWS_GNU_RUNNER=wine
export YAMAAR_TEST_FIXTURE='Z:\tmp\fixture.dll' YAMAAR_PLUGIN_WORKER='Z:\...\x86_64-pc-windows-gnu\debug\yamaar-plugin-worker.exe'
xvfb-run -a cargo test -p yamaar-shm -p yamaar-plugin-host -p yamaar-plugin-sandbox -p yamaar-plugin-worker -p yamaar-plugin-engine \
      --target x86_64-pc-windows-gnu --no-fail-fast -- --test-threads=1
```

See also [../status/KNOWN-LIMITATIONS.md](../status/KNOWN-LIMITATIONS.md), [AUDIO-ENGINE.md](AUDIO-ENGINE.md).
