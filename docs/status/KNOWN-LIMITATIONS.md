# Known limitations

Two groups: **A** items are checked against the current source or an existing recorded report; **B** items are carried forward from earlier per-checkpoint notes and were **not re-verified** in the documentation rebuild. The previous `KNOWN_LIMITATIONS.md` (273 lines of per-checkpoint entries, many marked by its own header as older than the code) is preserved in the documentation backup; entries that the source now contradicts were dropped (for example "editing while playing is not supported", "no recorder", "no dirty-rectangle redraw", "no tooltip system": the source has the renderer swap, `recorder/`, `yamaar-gfx/src/dirty.rs` and `app/tooltips.rs`).

## A. Checked

### Platforms and hardware
* Only Linux x86_64 (headless, Xvfb) has been built, run and tested completely. The Windows version was built with MinGW and ran **under Wine 9 only** ([../platforms/WINDOWS.md](../platforms/WINDOWS.md)); it was never started on Windows. macOS is type-checked only: never linked, never run ([../testing/VERIFICATION.md](../testing/VERIFICATION.md)).
* No real audio device and no real MIDI device has been used in any recorded test. Third-party plug-ins ran headless on one Linux machine only ([../architecture/PLUGIN-HOST.md](../architecture/PLUGIN-HOST.md), *Recorded third-party runs*).
* Linux: X11 only; no Wayland back-end. Fullscreen/maximise were never run with a window manager.

### Tests that did not pass every time
Two groups of audio tests used to fail now and then on a busy machine. Both causes are known since 2026-12-26:

* `audio_device_transitions.rs` (three monitoring tests): a **fault of the program**. The cushion between a monitored input and the output was too small for a slow or differently clocked input and never grew, so the sound broke off again and again. Fixed in `MonitorRing`; they passed in every run since (five alone, one in the complete suite, one as a Windows program under Wine), in 11 s instead of about 40.
* `a_jump_during_playback_never_plays_stale_audio` (`stream_render.rs`): a **fault of the test**. It expected a gap after every jump; on a busy machine the data sometimes came in time. It now compares the counted gaps with the blocks that lacked audio. 0 of 636 runs failed under load (before: 47 of 941). The audio was never wrong.

* `recording_undo_shell.rs`, loop recording: a **fault of the test** microphone, which delivered about 89% of real time under Wine. It keeps real time now (30 of 30 runs passed).
* `audio_everywhere.rs`, the plug-in dialog test, under Wine (`BadWindow`): a **fault of the program** that only Wine shows. The worker that first needed the Wine desktop started it inside its own job and took it along when it ended. Fixed 2026-12-28; `desktop_survives.rs` fails without the fix.

Tests that measure time (`waveform_shell.rs`, `recording_undo_shell.rs`) can still fail on a machine that is much slower than the test expects, for example a debug build under Wine. **One green run of the complete suite does not prove that every run is green.** Under Wine, `gesture_undo.rs` failed now and then (908 of 1000 undo steps kept): a **fault of the program** that Wine shows. Of two threads asking for the free memory at once, one was told 0 bytes, and the undo budget fell to its 32 MiB floor. The query is made one call at a time now.

### Editing while playing
* A structural edit is crossfaded over 5 ms. Built-in effects keep their state; what each edit keeps is listed in AUDIO-ENGINE.md, "What an edit keeps".
* A change of built-in effect order (or of a delay or reverb bypass) is heard only after the effects' memory has been copied. The wait grows with the number of long delays and reverbs; it was not measured on its own.
* **A new order of hosted plug-ins is heard late, and is exact only for plug-ins that second instances can stand in for.** While the song plays, the old order goes on while second instances are warmed: for as long as their memory was measured to be (about 0.1 s for effects without one, at most 10 s), or, without a measurement, for at least 4 s (the longest reported tail, at most 10 s); then a 20 ms crossfade. The second instances start from the saved settings and hear only that stretch, so these differ from "the new order had always been": a plug-in that keeps something its settings do not hold (a frozen buffer, a learned noise profile, a sample recorded into it), free-running oscillators and random modulation (their phase starts afresh; the built-in pitch correction is of this kind), and memory longer than 10 s (an endless reverb, a long feedback delay).
* **The measured memory is an estimate from one test signal** (loud noise with a low tone, then a quiet signal). A memory that only other material fills is not seen, and the new order is then heard before it is complete. It was tried with the built-in effects and with test fakes and fixtures, not with third-party plug-ins. Measuring loads two more instances of each moved plug-in for a few seconds (memory, and processor time on a background thread); a plug-in that does not allow that, and every plug-in that runs in the program's own process, is not measured and gets the fixed time.
* **Both chains run during the warm-up**, apart from the built-in effects in front of the first thing that changed, so the changed part of the track costs twice as much for that time, and the doubled plug-ins twice the memory. In a project near the machine's limit this can cause dropouts for those seconds. A plug-in that allows one instance only, or whose licence does, gives the fallback below. An edit other than a mixer value made to that chain during the warm-up is heard when the warm-up ends. Every further change of order starts over unless it is the same second instances. Pause during a warm-up ends it: after Play the new instances may still be short of history.
* **Where no second instance can be made or it stops working** (crashed, settings unreadable, module gone or changed), and for plug-ins reordered while another project or sample rate is loaded, the running instances swap places at one instant: what they hold was made in the old order, and behind worker pipelines both orders are heard for up to two blocks. The program says so in the status line. Instruments are never doubled.
* Measured with stand-ins only (`hosted_transition.rs`: saturator, filter, echo, reverb, compressor; 11 synthetic materials; 44.1 and 96 kHz). No third-party plug-in was used and nobody has listened.
* Smoothing that step changes 1 to 3 ms after the switch. A genuine sharp edge of the signal that falls exactly on the switch is softened by it.
* A plug-in that is removed, replaced or bypassed rings out, with limits: 60 s at most; sound that neither falls nor pauses for two seconds (also an infinite reverb or a frozen delay) is faded out after a few seconds; at most 16 such units per track (with one more the oldest is faded out; more than 8 extra leaving within 100 ms are cut) and 64 instances in all; none for a track that is removed altogether (what its plug-ins held is emptied, not played later); a stop, a seek, a new audio stream or another sample rate ends them. A plug-in that does not keep its tail when its input goes silent cannot be made to.
* A plug-in that stops processing while its input is silent, restarts itself, or misbehaves when run on is outside what this can guarantee. State changes and latency changes that a plug-in makes by itself during a transition were not tested. A second instance gets the saved settings and nothing else; automation of a moved plug-in is played to both, but is not part of the measurement.
* A plug-in's latency goes with it at once when it is removed or bypassed, so the track moves in time; its tail then comes that much later than the signal it was made from.
* A plug-in in a worker process is one block of pipeline behind (the block size, reported as latency). A new order of such plug-ins is prepared as above; only in the fallback is a mixture of both orders heard.
* Whether a plug-in really forgets its delay lines when it is told to (`setProcessing(false)`, sent when its tail is ended) is its own affair; one that does not may play old sound when an undo brings it back.
* Removed delays and reverbs ring out only while the project stays open, at most 8 of them. A delay or reverb that is *replaced* by one of the same kind with another identity starts empty; the old one rings out beside it.
* A new audio stream (device, rate or buffer change) starts all effects afresh. A clip streamed from disk restarts its stream at a structural edit, as before.
* The callback cost was measured only on a two-core Linux virtual machine, by timing `LiveEngine::process` (no sound device). The engine's repeatable worst stayed at or under 0.61 of the deadline in every combination, but single callbacks still missed it now and then, with and without edits, also under `chrt -f 80`. A control loop with no engine in it was interrupted for up to 53 ms on the same machine, so the virtual machine causes late callbacks; that it causes **all** of them has not been proved. Nothing is guaranteed for other machines, drivers or heavier projects.
* In a debug build only the engine's own crates are optimised.
* A plug-in or external device that ignores "all notes off", pedal-up or pitch-wheel centre cannot be made to obey them.
* While stopped or paused, an instrument that was just let go of is rendered for at most 10 seconds; a longer release is cut there.

### Plug-ins
* **Windows (VST3) and macOS (VST3, Audio Units) are not verified on those systems.** The Windows code ran under Wine; the macOS code was only type-checked, never linked. The plug-in manager says so there.
* Not supported anywhere: CLAP, VST2, AAX, Audio Units version 3; plug-ins built for another processor (no bridging); more than two channels per main input or output. Out-of-process hosting is crash isolation, **not** a security sandbox.
* LV2: no CV ports, no Gtk or Qt windows, presets of a bundle are not listed, no `state:makePath` or `isLive`; the end of a render allows 2 seconds for the plug-in to ring on, because LV2 cannot say how long it does. An LV2 plug-in that needs one of these is refused with the reason, or works without its window.
* Audio Units: a unit without a Cocoa view has no window. Notes a unit plays itself are received in the form version 2 units use; units that offer only the MIDI 2.0 event-list form give none, and pure MIDI processors (`aumi`) are not listed.
* macOS before 14.4: the application and a plug-in's worker look for work every 0.2 ms instead of waking each other, which costs processor time. From 14.4 on they use the system's own wake-up; that was never run.
* While a dialog of a plug-in's own is open (choosing a file, for example), on Windows and macOS nothing can be read from that plug-in: a save writes the settings last read, with a note, after waiting 4 seconds. The audio goes on.
* Without a usable worker program (missing, wrong, another build) no plug-in can be scanned, loaded or rendered. The application never runs plug-ins inside itself instead; `YAMAAR_PLUGIN_BACKEND=inprocess` does that when the user asks for it, for playback and renders alike, and a crash then ends the program.
* `PATH` is not searched for the worker: it has to be beside the program, in `../libexec/yamaarstudio/` or `../lib/yamaarstudio/`, or named by `YAMAAR_PLUGIN_WORKER`.
* A render ends when a plug-in in it crashes or takes more than 20 s for one block; there is no setting for the limit and no partial file. A plug-in that was already a suspect when the program started is left out with a warning, not an error.
* A render runs each plug-in in a process of its own and hands over every block of 1024 frames and waits, so projects with many plug-ins render somewhat slower than they did in-process (not measured).
* The `in use` mark of a loaded plug-in stays if the application ends abnormally: that bundle is then a suspect until **Rescan All**, even if the plug-in was not the cause.
* A plug-in's own window is opened by its worker and is not embedded in the application. No person has used one here: opening, a synthetic click and closing are tested with the fixtures (X11; Windows under Wine), opening and closing alone with real plug-ins on X11.
* Settings changed after the last save or recovery copy and not reported as parameters (a preset chosen in the plug-in's window, a loaded sample) are lost if its worker crashes. Changed parameters are kept.
* An unsaved change that a plug-in makes to itself without telling the host and without its window open does not mark the project as unsaved; Save writes it all the same.
* Saving waits for each plug-in in turn, up to 20 s for one that does not answer (it is then ended and recorded as crashed). The window does not redraw meanwhile; the audio goes on.
* Saving while nothing plays, with a parameter change the plug-in has not taken yet, gives that plug-in one frame of silence. While playing it costs nothing.
* With in-process hosting, control work still holds the instance, so blocks may pass dry, and loaded bundles are not rescanned. A render then uses the same loaded module as the live plug-in from another thread, which some plug-ins do not stand (DPF plug-ins crashed in about 1 of 100 tries when two threads used one module). Worker processes do not have this problem.
* Of the 36 third-party VST3 plug-ins tried, 1 (`ZamEQ2`) is refused for invalid output; all 36 are built on one framework (DPF). Of 719 LV2 plug-ins, 2 crash by a fault of their own (`Calf Wavetable` 0.90.3, `padthv1`) and are refused, and 7 are broken as packaged.

### Text and fonts
* The built-in stroke font (`yamaar-gfx/src/font.rs`) has 95 printable ASCII glyphs; other characters draw as an empty box. The interface draws with the embedded Inter (`sysfont.rs`), but there is **no kerning, shaping, right-to-left layout, IME, or font fallback** (missing glyphs draw `.notdef`). Scripts that need shaping (for example Devanagari) are not supported.
* Interface language: English only is built in; the language pack mechanism exists ([../LANGUAGES.md](../LANGUAGES.md)).

### Export and media
* MP3 and Ogg Vorbis export need the user's own `ffmpeg` (`YAMAAR_FFMPEG` or `PATH`).
* FLAC export offers 16-bit and 24-bit only (`FileFormat::Flac` depth list in `export.rs`).
* HE-AAC SBR/PS is not implemented; unverified variants: AAC LTP in channel pairs with `common_window`, SSR, coupling channels, 960-sample frames, fragmented MP4; MP3 free-format, CRC checking, mixed blocks; ALAC compressed 20/32-bit; Vorbis floor 0 and chained streams.

### Project model
* Rack creation caps: 64 channels, 64 patterns (`yamaar_model::rack::MAX_CHANNELS`, `yamaar_model::patterns::MAX_PATTERNS`). The channel cap applies to creating channels only: a project with more channels loads, validates, edits and saves unchanged (ADR-0013, amended 2026-12-11). The Beat Station's 64-row layout and render cost are not measured on real hardware.
* Mixer Insert numbers are bounded by `MAX_INSERT` = 1,000,000,000.
* Live playing ([ADR-0031](../decisions/ADR-0031-live-instruments-per-track.md)): notes begin at the start of an audio buffer, not at their exact time inside it. The MIDI Editor's preview of a note plays the keyboard's plug-in or the built-in sound, not the edited track's instrument. While the Beat Station is open and no MIDI track listens, the selected channel is played.
* Clips without a track ([ADR-0030](../decisions/ADR-0030-clips-without-a-track.md)): MIDI clips are silent until they have a track; clips from a project saved before this version do not know which track they came from.
* Beat Station: no automation of a channel's own knobs or of its plug-in's parameters; live playing is not recorded into a pattern; one channel at a time; an instrument plug-in's problem is shown when its editor is opened, not on the channel row ([ADR-0020](../decisions/ADR-0020-fixed-inserts-one-channel-address.md), [ADR-0021](../decisions/ADR-0021-beat-station-instruments.md)).
* Arrangement: one time signature for the whole song; markers cannot move or copy a section; crossfades are made by a command and do not follow a tempo change.
* Tempo changes ([ADR-0026](../decisions/ADR-0026-tempo-track.md)): jumps only, no ramps; importing a MIDI file takes its first tempo; PAT mode plays at the first tempo; a frozen track must be frozen again after one.
* Takes ([ADR-0027](../decisions/ADR-0027-takes.md)): audio only; each round of a loop recording can lack its last few milliseconds (the delay of the input); loop recording does nothing while a MIDI track is armed; a take whose clip has an audio edit is drawn without its waveform.
* Automation clips ([ADR-0025](../decisions/ADR-0025-automation-clips-and-control-strip.md)): one control for each clip, no LFO shapes. The menu of a plug-in parameter is on its name; a right-click on its slider still resets it.
* MIDI learn ([ADR-0028](../decisions/ADR-0028-midi-learn.md)): continuous controllers only (no notes, buttons, NRPN, 14-bit, relative encoders), no pick-up mode; a learned knob does nothing while the mouse holds a control.
* Beat Lab Mode is removed (ADR-0032). Legacy lane names, colours and icons are kept in the file but have no screen; lane Mute / Solo can only be cleared all at once. Gone with the mode: reordering tracks by dragging a lane header, reordering the lower editor tabs, typing any Insert number for a clip that has no track, and a crossfade between clips of different rows. In a very narrow window the Audio Editor hides its Insert selector.
* Downgrading a project to an older format is not supported.

### Process
* The test suite leaks temp directories in `/tmp` (about 174 MB per plug-in-worker test process) and Xvfb leaves lock files; both filled the disk on the test machine. A full disk crashes the linker. The Dashboard and control-audit helpers (`control_audit.rs`, `dashboard_features.rs`, `dashboard_behaviour_shell.rs`, `dashboard_parity_shell.rs`) also leave their `yamaar-audit-*` and `yamaar-dash-*` folders; these were removed by hand after the run of this change.
* Wide uncertainty in the benchmark ([PERFORMANCE](../development/PERFORMANCE.md)); two parallel plus two serial full runs do not prove the absence of flaky tests.
* No `rust-toolchain.toml`; builds use whatever stable toolchain is installed (rustc 1.100.0 was used, and 1.91.1 for the Windows build). A newer toolchain may add clippy lints.
* The project licence is not chosen; there is no `LICENSE` file ([../legal/LICENSE-DECISION.md](../legal/LICENSE-DECISION.md)).

### Editor Bar and floating editor window
* The floating editor window is a real native window on Linux (X11). Its opening, title, move, resize, close, Dock and Full were run under Xvfb (`crates/yamaar-gui-tests/tests/floating_editor_x11.rs`). Not run on a real display with a window manager.
* Windows: opening, moving, resizing, focusing and closing are implemented; the main window's part of it ran under Wine (`yamaar-gui --selftest`), the floating window itself did not.
* macOS: the window cannot be moved, read back at a position, closed from code or resized by the program. It opens where the system places it. Whether its own close button docks the editor was not checked.
* The floating window's position and size are kept while the app runs, not saved in the project or in preferences; a new run opens it at the docked panel's place and size.
* Full is applied at once in the Editor Bar. The Hide/Show slide (180 ms) is animated; the slide's motion has no pixel-level test, only its state and completion are tested.
* Tips: the Full and Detach controls have the original's wording in the main window. The Hide control, and the Dock control of a floating window, have no tip; the floating window shows no tips at all.
* Popups (menus, pickers) opened from the main window do not appear in a floating window, and the reverse; keyboard focus is not routed per window.
* The Editor Bar tabs and Full/Hide/Detach/Dock are tested headless (state, layout and input) and, for the floating window, through the native X11 window. The macOS input path has no test; the Windows one ran under Wine.

### Dashboard: its own window sizes
* The workspace never has less than 1480x720 units of room: a smaller window shrinks it (`yamaar_ui::studio::MIN_VIEWPORT`). The Dashboard undoes that shrinking and arranges itself for the real window, down to 980x600 units (`dashboard/surface.rs`). So in a small window the Dashboard's text is larger than the workspace's.

* Settings/audio pages: some rows of the original are not ported (a "Rec. offset" typed value, per-channel input selection, MIDI output listing details).
* Input channels: capture channel count limited (`MAX_CAPTURE_CHANNELS` = 32 in `yamaar-audio-io/src/device.rs`, verified; the original supports more).
* Audio devices ([AUDIO-DEVICES.md](../architecture/AUDIO-DEVICES.md)): no ASIO and no exclusive mode on Windows; no Realtek device, sound card or Mac was ever used in a test; recovery from sleep, a changed format and a stalled CoreAudio queue was tested with injected failures only; a recording ends when its device is reset or changed; closing a winmm or ALSA stream whose device hangs can block the application (winmm: up to 10 s).
* Record: punch and pre-roll are not saved with the project; MIDI recording was never tried with a real keyboard; the metronome click was never listened to on hardware.
* MIDI input/output: WinRT MIDI deliberately deferred (WinMM and CoreMIDI exist).
* Automation of hosted plug-in parameters is evaluated about every 32 frames, not sample-accurately; plug-in-initiated parameter edits are not written back as automation.
* Dashboard ([DASHBOARD-PARITY.md](DASHBOARD-PARITY.md), section 0): no CPU figure on Studio Status; dates in UTC; sample channels of the Beat Station play at native pitch only (ADR-0016); not run on Windows or macOS, where *Show in folder* and the file dialogs are UNVERIFIED.
* Menu/settings details (the "Browse..." folder chooser for export typed instead) may have changed since; check the screen before relying on them.
* Tooltips (group A, from the source): the DAW-wide tooltip rework, including its later pass over the Plugins tab's effect editors, the Tune editor, the Notes panel, the Browser Settings page, the Audio Editor's pop-overs and inspector pages, the Dashboard's Plugin Manager page, the mixer routing graph and the floating editor window, is not built or tested yet. Tips cannot be reached from the keyboard (no focus traversal), though `StudioApp::describe_at` gives the same description at any point for an accessibility layer. See [../architecture/TOOLTIPS.md](../architecture/TOOLTIPS.md).
* Render keeps the whole mix in memory (about 8 bytes per frame per channel pair); very long exports need that RAM; the 4 GB file limit is checked.
* Auto-save recovery copies do not distinguish two simultaneously running instances.

See also [ROADMAP.md](ROADMAP.md) and [../testing/evidence/campaign-11-1/REMAINING_LIMITATIONS.md](../testing/evidence/campaign-11-1/REMAINING_LIMITATIONS.md).
