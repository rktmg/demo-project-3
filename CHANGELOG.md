# Changelog

Newest first. Entries before the documentation rebuild were carried over unchanged from the previous `docs/CHANGELOG.md`; they use the project's old checkpoint ("CP08x", "Campaign N") names, and some of the paths they cite no longer exist (the documents they mention are preserved in the documentation backup delivered with the rebuild).

## Studio is the only workflow (Beat Lab Mode removed)
- **Removed: Beat Lab Mode**, its mode switch, lane rows, toolbar, Pencil and the PAT / SONG buttons (ADR-0032).
- **Moved into Studio:** editing pattern notes in the MIDI Editor, routing a Channel Rack channel to a Mixer Insert, all Mixer Inserts (**View > All Mixer Inserts**), looping one pattern (**PAT** in the Beat Station), and the Audio Editor's Insert selector.
- **Kept:** patterns, the Beat Station, pattern clips and Mixer Inserts. Older projects open and sound the same; lane data is read and written back. A stored lane Mute / Solo still applies, the footer says so, and **Edit > Clear Legacy Lane Mute / Solo** switches it off (undoable).
- Removed with it: the edit commands that renamed, moved and deleted lanes or put a clip on one.
- Known differences are listed in Known limitations. The project format does not change (version 22).

## A new order is heard as soon as it is ready
- **Changed: the wait after moving a hosted plug-in is no longer at least 4 s.** How long each effect of the changed chain remembers its input is measured (hosted plug-ins with two extra instances in workers), and the new order is heard once that much has been run: about 0.1 s for effects without memory, at most 10 s. Without a measurement the previous fixed time applies.
- **Faster: built-in effects in front of the moved plug-ins run once, not twice, during the wait**, and keep exactly what they held.
- **Fixed: a second instance that crashed during the wait took over and passed the signal through dry.** The running instance is kept and the user is told.
- **Fixed: a setting changed in a plug-in's own window during the wait was lost at the change-over.**
- **Fixed: another edit during the wait left the built-in reverb and delay of the changed track empty** while only the rest of the wait was served.
- **Fixed: "a very long tail" was judged in frames**, so at 96 kHz already from 5 s on; it is 10 s at every rate.
- The status line says when a plug-in's own movement (LFO, random) may differ, or a plug-in could not be prepared.
- The project file is unchanged; the format version stays 22.

## A new order of plug-ins is prepared beside the old one
- **Changed: moving hosted plug-ins while the song plays no longer swaps the running instances.** New instances with the same settings are run unheard beside the old order for at least 4 s, then a 20 ms crossfade goes to them. No dip, spike or stale echo was measured with test plug-ins. The new order is therefore heard a few seconds later; the question before the move and the status line say so. Undo, redo and dragging work the same way. Plug-ins that keep state outside their settings start that state afresh (Known limitations).
- **Fixed: after a plug-in's latency changed, or with plug-ins added after other edits, the program believed a build was still pending:** a change-over was never reported as done, and mixer changes rebuilt the whole project each time.
- The project file is unchanged; the format version stays 22.

## A warning before a reorder that will be heard, and no more prediction between edits of one song
- **Added: moving a hosted plug-in up or down while the song plays asks first** where it can be heard: what is not known about a plug-in in this process, that a tail may change, or that plug-ins in worker processes give a mixture of old and new order for a moment. The answer comes from what the host knows about the loaded instances, not from plug-in names. Cancel leaves the order. The status line says the new order plays once the engine confirms it.
- **Changed: an edit that changes the order of hosted plug-ins together with other things** (a built-in effect added, a track added ...) no longer plays a predicted continuation. The instances go on in their new places, as when the order alone changes. The prediction is left for another project or sample rate.
- **Fixed: All Sound Off (CC120) and All Notes Off (CC123) from a keyboard left notes sounding** in the built-in voices, and in a plug-in instrument that does not map the controller.
- **Changed: a plug-in that runs in this process is no longer cleared on the audio thread** when its tail is over; the control thread does it, and the plug-in is passed through until then.
- The project file is unchanged; the format version stays 22.

## Hosted plug-ins keep sounding through edits, and ring out when they go
- **Changed: reordering hosted plug-ins no longer uses a predicted continuation.** Each instance simply goes on in its new place; a step at the switch is smoothed over 1 to 3 ms (1 ms unless a low tone needs a gentler ramp); the fixed 3 ms ramp used before was itself the cause of the 4.2 dB dip between the drive and filter test plug-ins (now at most 1.7 dB). The linear prediction remains only as a fallback for edits that change built-in and hosted effects in a way neither side can render.
- **Fixed: an undo could play old audio:** a plug-in whose tail had been closed, or whose track had been removed, came back still holding it. It is now reset.
- **Fixed: an effect added (or brought back by undo) while playing lost its tail** when it was removed: it was faded at its output and cut after 10 ms.
- **Fixed: a removed or replaced instrument kept its pitch wheel bent** on the channels where it had been moved; it is now put back, followed by "all notes off".
- **Changed: a removed, replaced or bypassed plug-in rings out** instead of being cut. The same instance runs on with its input faded out until it has been quiet for 4.5 s, or for at most 60 s; up to 16 ring at once on a track. A removed or replaced instrument is first told to let go of its notes and pedals.
- **Changed: an added or switched-on effect plug-in fades in over 10 ms.**
- A plug-in that is put back while it still rings (undo) is the same instance. One that is no longer in the project is released by the control thread when its tail is over.
- The project file is unchanged; the format version stays 22.

## Effects keep their state and tails through edits
- **Changed: reordering built-in effects no longer uses a predicted continuation.** Their state is copied into the new chain while the old one plays, then the two real renderings are crossfaded. The prediction (splice) is used only where two hosted plug-ins change places.
- **Changed: a bypassed, switched-off or removed delay or reverb rings out** instead of being cut, and is the same effect when switched on or put back.
- **Fixed: a drum hit starting during the splice lost up to 11 dB of its attack** (kick and snare now within 1.1 dB).
- **Fixed: a latency-compensation delay whose length changed started empty.**
- **Fixed: the undo history could shrink to 32 MiB** when two threads asked Windows (seen under Wine) for the free memory at once.
- The project file is unchanged; the format version stays 22.

## No dip when effects change places; pedals, pitch wheel and tails
- **Fixed: a change of the order of effects dipped the whole mix for about 10 ms.** The mix is no longer faded out. The new order takes over after about 2 ms, and for 5 ms it is crossfaded with a continuation of what was last heard, worked out by linear prediction. That continuation is an estimate, not the old effects running: it is close for held tones and chords. Noise is made up at a similar level and colour; attacks are not predicted (see Known limitations).
- **Faster: what a change of the order of effects costs the audio callback.** The prediction's work is vectorised and spread over about 2 ms of audio, and compensation delay lines are swapped instead of copied. It follows voice-like, synthesiser and bass sounds more closely, also at 88.2/96 kHz (order 128 at all rates). Debug builds now optimise the crates the callback runs in.
- **Fixed: a jump between the echoes of a delay at a change of order**, when a new echo began while the transition was being prepared. The preparation is now checked against what was heard since and redone if it no longer fits.
- **Fixed: with many equalisers, every spectrum analyser did its FFT in the same audio callback**, a regular spike in callback time.
- **Fixed: every structural edit cut the tails of the built-in effects** (reverb, delay ...). An effect that stays on its track goes on with what it holds, also when its place changes.
- **Fixed: a structural edit emptied the delay lines of latency compensation**, leaving a gap as long as the delay, and **struck the notes of the built-in synth again**.
- **Fixed: a pitch wheel or sostenuto pedal stayed where it was** in a plug-in instrument after its track was disarmed or "all off", on a MIDI output, through MIDI thru, and when its MIDI device was unplugged (the sustain pedal too).
- **Fixed: "all off" left the sustain pedal down and the pitch bent in the built-in synth**, so the next key did not end.
- **Fixed: after a change of the audio device or its settings, a plug-in instrument could keep notes, pedals and bend** it had been given before.
- The project file is unchanged; the format version stays 22.

## Changes of plug-in order, pedal and keys at stop, jump and edit
- **Fixed: when an edit changed the order of two plug-ins, the old sound left one of them out for 5 ms.** One plug-in cannot be run once in two orders, so such an edit now fades the old sound out (5 ms), changes over, and fades the new one in (5 ms). The whole mix dips; every other edit still crossfades.
- **Fixed: notes of the song held by the player's sustain pedal went on sounding after Stop, a seek or a loop** in a plug-in instrument. The pedal is lifted for a moment there and pressed again.
- **Fixed: an edit while stopped or paused, two edits close together, and Stop followed by Play under a held key could click.**
- **Fixed: a plug-in that was loaded again could be swapped back to the old instance** by a change of a fader or another mixer value.
- **Fixed: a mixer change while stopped cut off an instrument that was still ringing out** after it was let go.
- **Fixed: a keyboard that sends on channel 2 to 16 had its sustain pedal, pitch wheel and other controllers on another channel than its notes** in plug-in instruments. Recording and MIDI thru keep the channel as sent.
- **Fixed: MIDI thru could leave the pedal down or the pitch bent** on the output device when it was switched off or its targets changed. A MIDI output of a track lets go of its clips' pedal and bend at stop and jump.
- The project file is unchanged; the format version stays 22.

## Plug-ins through edits, loops and jumps
- **Fixed: a plug-in effect was run twice for the 5 ms in which an edit fades in.** The old and the new sound now share one run: its input and side-chain key are faded from the one to the other.
- **Fixed: a key held on a plug-in instrument was struck again when the loop went round, the song jumped or was started.** It sounds on now; only the clips' notes end and start. Notes held by the sustain pedal are no longer cut by a loop.
- **Fixed: a key pressed and released within one audio block could go on sounding** in a plug-in instrument.
- **Fixed: a sustain pedal that was down while its track was disarmed stayed down** in the plug-in.
- **Fixed (under Wine): closing one plug-in's worker could end another with an X11 `BadWindow` error.** A worker that was the first to need the Wine desktop started it inside its own job, so the desktop ended with the worker.

## Fixes from the audit of "One project in memory"
- **Fixed: editing while playing with a key held could click, and could cut a note.** For the 5 ms in which the old sound fades into the new one, only the old one lost the live keys and the monitored input. A ringing Beat Station sample and a held key of a plug-in instrument were also cut by an edit; they go on now.
- **Fixed: a key held on a plug-in instrument fell silent when the loop went round or the song jumped;** it is struck again.
- **Fixed: a key held while its track was disarmed (or another channel chosen) could go on sounding** in a plug-in instrument until the song jumped. This came with the change above that keeps notes through an edit, and was never on `main`.
- **Fixed: a plug-in instrument was run twice for the 5 ms in which an edit fades in** (it got the same stretch of the song, and its notes, twice).
- **Fixed: adding and removing tracks in one change could put them in the wrong order** (release builds only; debug builds refused the change).
- **Tests and test tools** (the program was not at fault): the scripted microphone delivered less than real time, so a loop take was sometimes too short; the fake Audio Unit host broke Rust's aliasing rules and failed in release builds; two plug-in worker tests, and two drag tests, used one folder.
- **Open: under Wine two plug-in windows at once can end a worker** with an X11 `BadWindow` error. A window manager makes it much rarer (see Known limitations).

## One project in memory, clips without a track, live instruments
- **Large songs are quick to edit.** Every edit, undo and save used to copy the whole project, and the interface kept two more copies. Copies now share their memory. With 5000 clips and 100,000 notes, renaming a track takes about 9 ms instead of 186 ms, and there are about 200 MB less in use. `docs/decisions/ADR-0029-one-project-copy-on-write.md`.
- **Deleting a track no longer hides its clips.** They are listed under the tracks, in both modes, with the name of the track they came from; drag them to a track, make a new one, or delete them. Clips keep their Beat Lab lane. MIDI clips say that they are silent without a track. `docs/decisions/ADR-0030-clips-without-a-track.md`.
- **Fixed: deleting a frozen track lost the clips it was frozen from** (only Undo brought them back). They come back with the deletion now.
- **Several MIDI tracks can be played live at once**, each with its own instrument, input device and channel, through its own effects and fader. Before, one plug-in played, and only for a track that listened to every input; all other tracks shared one plain sound that went past the mixer. The sustain pedal works on the built-in sound. `docs/decisions/ADR-0031-live-instruments-per-track.md`.
- **Fixed: every armed MIDI track recorded every MIDI device.** A track now records what it listens to.
- **Fixed: keys that were held stopped sounding when the song was edited.**
- **Fixed: input monitoring had a short gap from time to time** when the input and the output were two devices, because their clocks differ. It follows the clock of the input now. On a busy computer it also ran dry again and again with the same small cushion; the cushion now grows until it suffices, and the delay that is shown grows with it. The three monitoring tests that failed now and then showed this fault; they are stable now.
- Fixed: a right-click on the names in the strip under the tracks opened the menu of the track behind it.
- Moving clips between Beat Lab lanes in a large song no longer takes time that grows with the square of the clip count.
- The project file is unchanged except for one optional clip key; the format version stays 22.
- **Windows: the whole program was built, linked and run for the first time, under Wine** (not on Windows itself). It opens its window, takes the mouse and the keyboard, and exports the same audio as on Linux. What that showed, and is fixed: a black console window opened next to the program, and another one with every helper program; file dialogs went through PowerShell and are the system's own now; a floating editor window could not be resized, focused or closed by the program; the Studio Status page had no disk figure. `scripts/windows_under_wine.sh` repeats it.
- The code passes the lints of Rust 1.100.

## Automation clips, tempo changes, takes, MIDI learn, live Beat Station
- **Every knob and fader can be automated on screen**, in both modes: right-click it for its automation lane, also the effect knobs and sends of Mixer Inserts, Returns and the Master, and plug-in parameters. The curve opens in a strip under the tracks. Automation Write records all of them. **Automation clips** hold a curve and are placed, moved, split and copied like other clips. `docs/decisions/ADR-0025-automation-clips-and-control-strip.md`.
- **The tempo can change inside a song.** Right-click the ruler: "Tempo change here...". Playback, recording, export, waveforms, tempo-synced effects, plug-ins and MIDI clock follow. `docs/decisions/ADR-0026-tempo-track.md`.
- **Recording over audio makes takes**, and so does each round of a loop (Record menu, "Loop recording"). Drag over the takes to choose what plays. Before, the old audio was cut away. `docs/decisions/ADR-0027-takes.md`.
- **MIDI learn**: a knob of a controller moves any fader or knob. `docs/decisions/ADR-0028-midi-learn.md`.
- **Beat Station channels are played live** from the computer keyboard and MIDI inputs: drums, samples, the synth and plug-ins. `docs/decisions/ADR-0024-live-beat-station-keyboard.md`.
- Fixed: a project that was saved with its loop on played straight through it until the loop was touched; so did every project after the audio device was changed.
- **The Pencil paints**: hold the button on a Beat Lab lane and drag, and the pattern is placed again and again. One undo step.
- A project without these features is unchanged, in its file and in its sound. The format version stays 22; versions from before open such projects and leave the new parts alone.
- Tested on Linux only, without a sound card, without a MIDI controller and without a third-party plug-in.

## Two workflows, one mixer and one engine
- **Mixer Inserts are fixed channels.** Routing a clip to an Insert changes only the clip. Before, the clip's Studio track became the strip of that Insert, and the next routing moved it again. Any number of clips can share an Insert. A track that carries an Insert in an older project keeps it. Why: `docs/decisions/ADR-0020-fixed-inserts-one-channel-address.md`.
- **The effects of an Insert can be opened, turned, moved and switched off** in the Plugins tab, in both modes, with the side-chain. Before, they could only be added and removed. **Installed effect plug-ins work on Inserts**, with their own window, their parameters and their settings in the project.
- **Studio Mode's mixer shows the Inserts in use** after the tracks. **A clip can be routed from its right-click menu** in both modes.
- **Beat Station: Synth channels sound, and instrument plug-ins can be channels.** Notes play a new sample channel at their pitch. Patterns have a swing. A channel with only Piano Roll notes is no longer silent. `docs/decisions/ADR-0021-beat-station-instruments.md`.
- **Ten more built-in effects**: Limiter, Gate, Saturator, Bit Crusher, Auto Filter, Chorus, Flanger, Phaser, Tremolo / Auto-pan, Utility. `docs/decisions/ADR-0022-more-built-in-effects.md`.
- **Audio clips show the waveform of their file.** The arrangement drew an invented one before, with the words "(silent demo)", also in real projects. A clip whose file is gone says "(file missing)".
- **Crossfade overlap** in the clip menu. **Markers** on the ruler (Intro, Verse, Chorus ...), with "Loop this section". `docs/decisions/ADR-0023-markers-crossfades-real-waveforms.md`.
- Fixed: the right half of a split audio clip, or a clip trimmed at its left edge, lost audio as soon as it was reversed, faded or edited in any way. Splitting an edited clip that was trimmed at its left edge cut the audio in the wrong place.
- Fixed: "Installed plug-ins" in the Device tab's "+ Add Effect" menu could not be opened. The Plugins tab's menu has it now too.
- Fixed: a long message no longer runs out of the box at the top left and over the buttons.
- The tests that start the plug-in worker find it with newer versions of cargo, which put each test in a folder of its own.
- Feature ideas were taken from the public feature list of the Nota DAW. Its source code (AGPL-3.0) was not opened and nothing was copied from it.
- Tested on Linux only, without a sound card and without a third-party plug-in.

## The YamAar Signature look (uncommitted working-tree change)
- **The whole application has a new look**: flat dark surfaces with thin edges, soft corners from one scale, one blue accent, violet for effects and automation, cyan for time and playback. The colours of tracks, clips and patterns stay the user's. It covers the workspace, Beat Lab, every editor and effect, the Dashboard, settings, menus, lists and dialogs, in all five themes and in high contrast. Why: `docs/decisions/ADR-0019-yamaar-signature-look.md`.
- **The layout did not change.** Every control, label and picture is where it was, in the same size, with the same words, tips and shortcuts.
- **New tests lock the layout** (`yamaar-gui-tests/tests/layout_lock.rs`, `layout_lock_text.rs`): about 27,000 control boxes, 3,000 pictures and 10,600 labels in 43 scenes and several window sizes are compared with records of the version before. `scripts/check_layout_lock.sh` shows that they notice deliberate mistakes. Icons are held to one pixel: the square of every icon is compared exactly.
- **Inter 4.0 (Regular and Bold) is part of the program**, with its licence, the SIL Open Font License 1.1 (`crates/yamaar-gfx/assets/fonts/`). The interface needs no installed font any more. On systems without Inter the words were drawn in another font before, so their widths change there.
- **The default theme is called "YamAar Signature"** (its place was "Graphite Pro"). The list still has five themes.
- **"Graphite Pro" comes as a theme file**, `themes/Graphite Pro.yamtheme`, for *Dashboard > Interface > Import...*: a new neutral palette, not the metallic look of before.
- **Theme files may set the panel, surface, secondary accent, text and border colours** too. They are kept for the next start, saved and exported with the theme. A background the user chooses afterwards replaces the panel, surface, text and border colours of the file. Older theme files work as before.
- **The theme in use is named correctly when it is a saved one**: the title of the Theme card, the lit button under Saved Themes, the Theme box of the Settings, also after a restart. Before, the built-in theme it stands on was marked. Choosing a built-in theme takes the light off the saved one.
- The built-in pitch effect is called "YamAar Tune" on screen (it was "Yam Aar Tune"). Projects are not affected. The searches of the Browser and of the Plugin Manager still find it by the old name.
- The application is called "YamAarStudio" everywhere on screen (the Dashboard, its About page, the title bar and the window's title said "Yam Aar Studio"), and the mode "YamAar Beat Lab". No text box moved or changed its size.
- **The tests that compared parts of the interface with captures of the original were replaced**: they compare with approved drawings now (`golden/look/`, `tests/support/approved.rs`), because the owner no longer asks for the original's look. The older approved frames in `golden/` were made anew.
- Tested on Linux only.

## Dashboard: one look with the workspace, repaired and completed (uncommitted working-tree change)
- **The Dashboard has the look of the workspace.** The same palette, type, title strips, sidebar rows, displays, fields and buttons, in every theme; there are no gradients or pictures. Projects are shown as mixer strips with their real tracks, clips and beats. The Dashboard fills the window in every size. Screenshots: `docs/screenshots/unified-ui/`.
- One source for the look: the design tokens in `palette.rs` and the controls in `controls.rs` are used by the workspace and the Dashboard. The workspace is drawn to the same pixels as before.
- **The "Unsaved changes" question and the lists of the Settings page are visible on the Dashboard.** They were open but not drawn, so the program seemed frozen.
- The workspace's splitters no longer catch clicks on the Dashboard. Typing in any of its text fields no longer triggers shortcuts or reaches the Notes panel behind it. Ctrl+S saves there, and Escape goes back to the workspace.
- **New projects can have a key and a scale**, saved in the project as the original does. The piano roll's key and *Scale Snap* are saved with every project now; before, they were lost.
- The Recording and MIDI Production templates have what their descriptions say: inputs 1 to 4, the metronome, one bar of count-in, scale snap.
- Record Audio arms an audio track that is there; it adds one only when there is none.
- Recent Activity names started projects and failed exports. *Show in folder* works for stems. The Plugin Manager lists every plug-in folder.
- A first start offers three steps in place of an empty list.
- Large colour gradients and shadows are drawn about four times faster, to the same pixels (`yamaar-gfx/src/canvas.rs`).
- **The tests that compared the Dashboard with captures of the original were replaced** (`yamaar-gui-tests/tests/dashboard.rs`): it is compared with approved frames of itself and with the workspace's palette now. Tests: `dashboard_redesign_shell.rs`, `dashboard_layout.rs`.
- Tested on Linux only.

## Audio device management on macOS, Windows and Linux (uncommitted working-tree change)
- **Settings > Audio has "Audio Output Device" and "Audio Input Device"**, starting with `Default Output` and `No Input`, and a "Refresh device list" button. The names per system, how devices are found, saved and recovered: `docs/architecture/AUDIO-DEVICES.md`.
- **Linux: PulseAudio, PipeWire and JACK are used directly** when they run, and each device is listed once under its own name. Before, ALSA's list named one card many times and offered converters as devices.
- **Windows: devices have their full names and a lasting identity, and sound goes through WASAPI** (shared mode, 32-bit float); winmm is the fallback. Before, a saved choice was a number that changed when a device came or went. There is no ASIO and no exclusive mode.
- **macOS: every device can be chosen**: the built-in output and microphone first, then USB devices, interfaces, HDMI, Bluetooth, virtual and aggregate devices. Before, only the system default existed, and sample rate and buffer size could not be changed.
- Linux without a sound server: a USB interface is remembered by its USB identity, not by the card id ALSA happens to give it.
- Virtual devices are listed and marked as not being hardware; ALSA's converters and `null` are no longer listed as devices, also by `yamaar devices`.
- A missing device is named in the status bar and on the page, also after a restart. Its place in the box says "(not connected)".
- The search for devices every 1.5 s no longer opens the playing device to ask what it accepts.
- Saved choices of earlier versions are understood. `audio-device.json` has two more fields, `outputName` and `inputName`.
- Tested on Linux against real sound servers with virtual devices, and under Wine. **Not run on Windows, on a Mac or with a sound card.**
- The test `audio_info_cache` no longer fails now and then: its tests emptied one shared cache for each other (15 of 1000 runs; 0 of 3000 now).
- **A recording never continues from another microphone.** PulseAudio and PipeWire moved a recording to another input when the chosen one was unplugged; now it stops, the take is kept and the reason is shown.
- **Choosing another input takes effect at once**: monitoring switches to it, a recording ends cleanly and says why. Before, the old input went on while the page showed the new one.
- **Windows: playback survives a device reset, sleep and a changed format.** The device is opened again under the running transport. The page shows the driver the input really uses.
- **macOS: an output that stops asking for audio is noticed** and opened again.
- "Running on" and "Active input" name the device the stream is really on. A sound server that starts after the application is used as soon as nothing plays.
- A sample rate the chosen input does not accept is refused with the reason, and several device problems at once are all named.
- **Linux: the application no longer crashes when a JACK server ends.** Closing a stream or the device list after that could end in `jack_client_close` with memory that libjack had already released. A lost server's devices also leave the list as soon as one stream reports the loss. Root cause and limits: `docs/architecture/AUDIO-DEVICES.md`, "Limits".
- `libpulse-simple` is no longer used; a hanging sound server no longer blocks closing a stream.
- Tests: `yamaar-audio-io/tests/{linux_services,windows_devices,mac_devices_native}.rs`, `yamaar-gui-tests/tests/{audio_device_transitions,recording_real_server}.rs`, unit tests in `labels`, `linux`, `alsa`, `pulse`, `jack`, `mac_devices`, `win_devices`; `yamaar-gui-tests/tests/audio_device_management.rs`.

## Plug-in host: audit and stabilisation (uncommitted working-tree change)
- **Windows and macOS: a dialog of a plug-in's own could cost its worker.** While it was open a save or a parameter read stopped the audio, and after a few seconds the application ended the worker as hung. Now the audio goes on, the command is answered "the plug-in is busy", a save uses the settings last read and says so, and a value set meanwhile is heard at once and shown later.
- **A plug-in that hung while it was loaded could leave programs it had started behind** (all systems) when the application gave up or the user cancelled. They end with the worker now.
- **LV2: plug-ins that take a null feature handle for a missing feature** work (Geonkick could not save its settings). Plug-ins that answer "error" where they have nothing to save (Carla's gain) are no longer refused; for one that ever had more than its ports it still is an error.
- **macOS: notes an Audio Unit plays itself are received.** The next beat is reported to units correctly (it was always "now").
- **macOS 14.4 and later: the application and a worker wake each other** instead of looking every 0.2 ms; older systems still poll. The shared block has a size macOS accepts as fixed; before, the size check would have failed on every Mac and an unprotected file been used. The worker asks not to be slowed down in the background. None of it was run on a Mac.
- **One plug-in of a bundle that crashes while it is checked no longer takes the others away.** It is listed with the reason and the rest is checked in a new worker (all 51 LV2 plug-ins of Calf were lost to one). A bundle in which none passes, or eight crash, is a suspect as before.
- **Audio from a worker is checked before it reaches the mixer.** A plug-in that damages the shared memory could pass on samples that are not numbers; such a block is silence now, and reported.
- LV2: an event with an impossible time could end the worker of a debug build; a window opened again could be shown messages of the last one.
- The settings changed since the last save go to the new instance of a plug-in that is made again while it is busy.
- `cargo clippy` is clean for the whole workspace on the Windows and macOS targets too (attributes in `yamaar-window/src/cocoa.rs`, a cast in `yamaar-test-x11`).
- Documentation: what a signed macOS release needs (`docs/development/RELEASE-PROCESS.md`), and new steps for the native runs (`docs/testing/EXTERNAL-VERIFICATION.md`, section 9).
- Tests: `yamaar-shm/tests/wake.rs`, `yamaar-plugin-host/src/au/midi_out.rs`, a dialog in `yamaar-plugin-worker/tests/audio_everywhere.rs`, programs left behind in `yamaar-plugin-engine/tests/remote.rs`, spoiled audio in `hostile_ipc.rs`, one crashing plug-in among others in `yamaar-plugin-worker/tests/crash_suite.rs`, a send and a return with both formats in `yamaar-app/tests/lv2_session.rs`.

## Plug-in hosting on more systems: LV2, Windows, macOS (uncommitted working-tree change)
- **LV2 plug-ins on Linux**: found, checked, inserted, automated, saved, rendered and recovered after a crash like VST3 plug-ins, in worker processes, with their X11 windows. A plug-in that needs something the host does not have is listed with the reason and not loaded. 719 real plug-ins were tried headless: 587 pass, 123 are refused with a reason, 7 are broken as packaged, 2 crash by a fault of their own.
- **VST3 on Windows**: loading, worker process, shared memory, windows, crash reports. Run under Wine with our tests and 14 real plug-ins; **not run on Windows**.
- **VST3 and Audio Units (version 2) on macOS**: written and type-checked for Apple Silicon and Intel; **never linked or run**. The plug-in manager says that hosting is experimental on Windows and macOS.
- One interface for all formats (`yamaar_plugin_host::hosted::HostedInstance`); the worker, the engine, projects and the plug-in manager no longer assume VST3. Projects keep the format of each plug-in; those saved before read as before.
- Plug-ins built for another processor or system are refused with a sentence that says so.
- `YAMAAR_LV2_FOLDERS` and `YAMAAR_AU_FOLDERS` join `YAMAAR_VST3_FOLDERS`: as soon as one is set, only the folders in the set ones are searched. `LV2_PATH` works as in other LV2 hosts.
- The mixer, the Device tab and the plug-in tab name the format of a plug-in instead of always "VST3".
- `Vst3Processor` is now `LocalProcessor`; `yamaar_core::plugin_formats` also says how far each format was checked on each system.
- Tests: `yamaar-plugin-host/tests/lv2_instance.rs`, unit tests in `yamaar-plugin-host/src/{lv2,au,io}`, `yamaar-plugin-worker/tests/audio_everywhere.rs`, `yamaar-plugin-engine/tests/lv2.rs`, `yamaar-app/tests/lv2_session.rs`; the existing plug-in tests now also build and run for Windows where they do not depend on Linux. Opt-in: `yamaar-plugin-host/tests/lv2_third_party.rs`, and `yamaar-plugin-engine/tests/third_party.rs` takes LV2 bundles too.

## Plug-in host reliability: renders, rescan, saving, worker identity (uncommitted working-tree change)
- **Export, stems, freeze, bounce and `yamaar render` run plug-ins in worker processes.** A plug-in that crashes, aborts, hangs (20 s for one block) or only gives invalid audio ends the render with its name and track; nothing is written and the program goes on. Before, renders loaded plug-ins inside the application. The rendered audio is unchanged.
- Cancelling a render works while a plug-in hangs, and a stem export can be cancelled in the middle of a stem (it used to finish the stem first). A failed plug-in ends a stem batch instead of leaving out one stem.
- **The worker check is no longer a number raised by hand.** `WORKER_ABI` is gone; both programs carry an identity computed from the worker's source files, and the worker checks it before it loads a plug-in. A missing, wrong or old worker is told apart in words, and a good one is picked up without a restart. The worker is also found in `../libexec/yamaarstudio/` and `../lib/yamaarstudio/`.
- **Rescan with plug-ins loaded.** Running plug-ins are scanned too and are not interrupted; a crashed one that passes, or one replaced on disk, gets a new instance with its settings. Before, loaded files were skipped.
- **Stopping or seeking could hold the audio thread for 3 seconds** when a plug-in's worker did not answer. The reset now travels with the audio.
- **Opening another project could show the previous project's plug-in settings**, when both had the same plug-in on the same track number, and saving then wrote them. Fixed.
- **Auto-save's recovery copies left out plug-in settings, and changing a plug-in's parameter did not mark the project as unsaved.** Both fixed; this also covers the copy made when another project is opened over unsaved work.
- A parameter value the audio thread had just taken could be missing from a save made in that moment. Fixed by ordering saves after the blocks already sent.
- Reading values, saving and watching a plug-in no longer make a block pass dry (out of process).
- A knob turned in a plug-in's own window reaches the project also while nothing plays. Values and note-offs in blocks that a late worker could not take are not lost.
- After a crash, changes made after the last save are restored by Reactivate; a crash while loading is recorded and not repeated at every edit; the crash of one instance no longer clears the `in use` mark of another.
- The plug-in manager shows which plug-ins the project uses, no longer shows a plug-in as ready when none can run, and drops problems that were put right.
- `PluginRegistry::new` no longer starts with in-process hosting, and `yamaar-plugin-run` uses workers like the application.
- `yamaar_core::plugin_formats` is the one table of formats, folders and bundle layouts per system. Nothing new is supported: VST3 on Linux only.
- Tests: `yamaar-plugin-engine/tests/{offline_isolation,live_lifecycle,editor}.rs`, `yamaar-plugin-worker/tests/audio_mode.rs`, `yamaar-app/tests/{plugin_session,plugin_worker_problem}.rs`, `yamaar-plugin-sandbox/tests/{fake_worker,dependency_guard}.rs`, unit tests in `yamaar-core/src/plugin_formats.rs`. Opt-in: `yamaar-plugin-engine/tests/third_party.rs`.

## Plug-in worker safety, compatibility and crash recovery (uncommitted working-tree change)
- **The application never runs third-party plug-ins inside itself on its own.** Without `yamaar-plugin-worker` no plug-in is loaded at all; the plug-in manager, the mixer strip and the Device tab say what is missing and how to put it right. `YAMAAR_PLUGIN_BACKEND=inprocess` still hosts in-process when the user asks for it, and offline rendering is in-process as before.
- Plug-in messages now reach the window, not only the terminal.
- **A worker from another build is refused.** Both programs carry a build revision (`WORKER_ABI`), reported in the worker's hello and in the audio link; a mismatch says to build both together. Raise it when the worker's behaviour changes.
- **A worker that goes down while a plug-in is in use** makes that bundle a suspect in the scan list, with the reason, so the plug-in manager lists it and the crash is not forgotten when the application closes. No other bundle's entry and nothing in the project is touched. **Reactivate** undoes it; **Rescan All** checks the file over.
- **The scan list's live mark is a field of its own** (`inUse`), not the entry's status: a plug-in loaded while its bundle was being scanned used to lose the mark, so a crash after that left no suspect behind. Older lists still read as before.
- **Saving while playing no longer costs a plug-in a block of silence.** The save waits briefly for the audio thread to take parameter values that are waiting; only when nothing is playing does it hand them over itself, now in one frame instead of 64. No parameter change is lost either way.
- **Shared memory: the worker's heartbeat sat on the bytes of the side-chain fields it had just reported.** Out of process, a plug-in's side-chain channel count read back as the heartbeat and "has a side-chain" always read false. The heartbeats were moved clear of the header words (audio link version 4).
- Tests: `yamaar-shm/tests/link.rs`, `yamaar-plugin-sandbox/tests/fake_worker.rs` and the store's unit tests, `yamaar-plugin-engine/tests/{hosting,remote}.rs` and its unit tests, `yamaar-app/tests/plugin_manager_page.rs` and unit tests in `yamaar-app/src/plugin_manager.rs` and `yamaar-ui/src/settings/plugins.rs`. Opt-in against real plug-ins: `yamaar-plugin-host/tests/third_party.rs` (new parameter save/reload check; 34 of 36 installed bundles checked and passing, 2 have no parameter this host can change).

## Plug-in scanning and hosting repairs (uncommitted working-tree change)
- The documented release build (`README.md`, `scripts/check_platform.*`) now builds `yamaar-plugin-worker` too. `cargo build -p yamaar-app` alone left the program unable to scan, with plug-ins running inside it. Where the worker is missing, Settings > Plugin management and the Dashboard now say how to build it.
- Bundles that crashed, hung or could not be loaded are listed under Problems; before, they appeared nowhere.
- A loaded plug-in is no longer shown as "suspect" in the plug-in manager.
- The host's `in_progress` marks and a running scan no longer overwrite each other's entries in `plugin-scan.json`.
- A scan whose worker cannot start now stops after three bundles and says why (the limit restarted with every bundle).
- Plug-ins that write a one-byte blank state and refuse to read it back now pass validation and load. Press **Rescan All** to retry ones already recorded as failed.
- A validation that passed earlier is no longer printed by `yamaar-plugin-scan` as a failure.
- A plug-in parameter changed while the transport was stopped is now in the saved project; before, it could be lost.
- A plug-in refused while a project was open (suspect, disabled or failed) is loaded after **Rescan All** or enabling it, without needing another edit.
- Writers of `plugin-scan.json` now lock it, and an unreadable file no longer empties the list in memory.
- New `YAMAAR_VST3_FOLDERS` replaces the standard scan folders; tests use it so installed plug-ins do not change their results.
- Tests rebuild the worker instead of using an existing one.
- Tests: `yamaar-plugin-engine/tests/hosting.rs` and `cli.rs`, `yamaar-plugin-worker/tests/cli_scan.rs`, unit tests in `yamaar-plugin-sandbox` and `yamaar-app/src/plugin_manager.rs`, `yamaar-plugin-engine/tests/manager.rs`, `yamaar-plugin-worker/tests/crash_suite.rs`, `yamaar-app/tests/plugin_manager_page.rs`, `yamaar-gui-tests/tests/architecture.rs`, one unit test in `yamaar-ui/src/settings/plugins.rs`.

## Edit commands during a held tempo or time-signature drag (uncommitted working-tree change)
- Undo, Redo, Delete, Cut, Paste, Duplicate and Split given while a tempo or time-signature drag is still held now end that drag: its step is closed, the command acts, and moving the pointer on changes nothing. Before, the later movements went into no undo step, so one Undo could also take back an unrelated earlier edit.
- Tests: `yamaar-gui-tests/tests/drag_safety_shell.rs`.

## Held mixer and effect controls (uncommitted working-tree change)
- While a mixer fader, pan, send level, Insert fader or pan, Insert selector, effect knob, EQ node, plug-in parameter slider or track height edge is held, Undo, Redo, Delete, Cut, Paste, Duplicate and Split do nothing. Before, an Undo during such a drag (a plug-in slider aside) was taken, and what the drag did afterwards was in no undo step. **This changes behaviour.**
- A control drag whose release never arrives ends at the next press and keeps what it did as one step.
- A project saved before a control drag reads as saved again after undoing it.
- Dragging an audio clip's or a Channel Rack channel's Insert selector no longer routes again on movements that stay on the same number. The audio clip selector also no longer converts the whole undo history.
- Plug-in parameter values are still not part of undo / redo.
- Tests: `yamaar-gui-tests/tests/mixer_drag_safety_shell.rs`, one more unit test in `yamaar-ui/src/app/drag_guard.rs`.

## Held drags: shortcuts, Channel Rack history, lost releases (uncommitted working-tree change)
- While a drag holds clips, notes, steps or an automation or controller point (also an audio fade, warp marker or inspector slider), Undo, Redo, Delete, Cut, Paste, Duplicate and Split do nothing, from the keyboard or the menu. They are not queued and work again when the button is released. Before, they could crash the app, move the wrong clip or leave wrong undo history. **This changes behaviour:** Undo no longer takes back a drag that is still held.
- Painting Channel Rack steps, dragging the velocity lane and dragging a channel's volume or pan knob no longer convert the whole undo history. A project saved before such a gesture reads as saved again after undoing it.
- A drag whose release never arrives ends at the next press. A tempo or time-signature drag left open no longer takes in the next edit, also when that edit comes from a shortcut.
- Tests: `yamaar-gui-tests/tests/drag_safety_shell.rs`, `yamaar-edit/tests/rack_continuation.rs`, unit tests in `yamaar-ui/src/app/drag_guard.rs`; `history_after_host_edits_shell.rs` now also presses the shortcuts during its drags, and one case in `clip_drag_history_shell.rs` now expects Undo to be refused while the button is held.

## Large-project memory and toolbar latency, part 2 (uncommitted working-tree change)
- A loaded project no longer keeps a second copy of its `assets`, `tracks` and `clips` data; saved files are unchanged.
- An undo step from a gesture keeps only the clips the gesture touched (everything else whole), not a copy of the clip list. Undo and redo results are the same; anything that form cannot hold exactly is recorded as before.
- The history budget now counts preserved (unmodelled) data, so it reflects what steps hold.
- The Studio view's own copies of the project are patched with what changed instead of being copied again, and reordering or restoring clips is linear.
- The audio engine's "did only mixer values change?" check no longer copies the project or builds a text of it, and a mixer-only change outside PAT mode is sent without copying the project. Not run with an audio device (UNVERIFIED on hardware).
- A finished recording, a freeze and a bounce no longer convert the whole undo history to whole-project deltas; earlier steps keep their small form.
- Opening a project (also Recovery and New from Template) drops the old undo history first instead of converting it and then dropping it.
- Dragging a fader, a pan, an Insert strip or an effect knob no longer copies the project's non-clip data on every movement.
- Only a press on a toolbar button counts as a toolbar press now: a press elsewhere on that row keeps its gesture, and a button press whose release never arrived no longer drops the next gesture's undo step.
- Later movements of a clip move, a clip resize or a Piano Roll note drag stay part of the drag's one undo step instead of converting the whole undo history on the second movement. Changes made on release (note overlap clean-up) are part of the same step. A drag that starts changing a further clip, or adds or removes clips, after its first changing movement still converts the history once.
- Tests: `yamaar-edit/tests/{steps,follow,host_edit}.rs`, `yamaar-project/tests/preserved_data.rs`, `yamaar-gui-tests/tests/{toolbar_history_shell,history_after_host_edits_shell,drag_history_shell,clip_drag_history_shell}.rs`, `yamaar-edit/tests/continuation.rs`.

## Click latency on large projects
- The write-back from the Studio view to the project, and the view rebuild after a typed command, find clips through an index instead of scanning the clip list once per clip.
- A toolbar press no longer leaves a gesture open, so switching tools does not copy the project; an edit that has no gesture no longer copies the arrangement to compare.
- Deleting one clip records that clip's exact inverse as its undo step instead of a whole-project delta. Behaviour, undo / redo results and visuals are unchanged.

## Toolbar button boxes
- The toolbar row's Add, Minimize, Expand and tool buttons (with Beat Lab's Pencil) now keep the same box when idle as Delete, Reverse and Automation, with the shared hover, pressed and selected looks. PAT, SONG and the actions of all buttons are unchanged. This departs from the original application, where these buttons were flat at rest.
- A pressed toolbar button is repainted on release even when its action changes nothing.
- The `ui-spec` toolbar and Studio window reference images now hold these idle boxes. They also now hold the Delete, Reverse and Automation boxes, which the earlier change that boxed those three had not copied into them. Only the pixels those boxes draw differently were replaced; the rest is still the original capture. Test limits are unchanged.

## Render window redesign (uncommitted working-tree change)
- The Render page is now a centred Render window over the Studio, opened by the header's Render button, File > Export / Render..., and the rail's Render button. The sidebar keeps the page it was showing.
- The window has a title bar, four card sections (Output, Format, Range, Options) and a Status card, a scrolling body, and a fixed footer with Close, Render and Cancel (Replace and Keep while asking about an existing file). Browse sits beside the destination field.
- The window is modal: only its Close button or Escape closes it (Escape first closes an open dropdown, or leaves a focused field). A press outside it does nothing. A running export keeps running; reopening the window shows its progress. A progress percentage is drawn on the bar.
- While the window is open, Studio shortcuts, menu keys, the computer keyboard, notes and piano keys and the wheel over the Studio are not used; typing goes only to a focused Render field. Ctrl+Z, Ctrl+Y and Ctrl+S inside a focused Render field do nothing (the field keeps no undo history), and never fall through to the Studio's own undo, redo or save.
- The render engine, the form's rules, the file and folder handling and the export requests are unchanged: `render_page::state`, the host's export and `take_render_requests` are untouched.
- Tests: `render_page::layout` unit tests (centring, cards, footer placement, scrolling footer, hit-testing); `crates/yamaar-gui-tests/tests/render_page.rs` (open and close paths, Close and Escape, outside presses, dropdowns, shortcut and typing routing, wheel, progress); `sidebar_pages.rs` and `hover_feedback_remaining_shell.rs` moved to the window.

## Browser folder tree for every category (uncommitted working-tree change)
- Instruments and Effects list their plug-ins in groups: a `Built-in` group, then one group per vendor (sorted, "Unknown vendor" last, each showing its plug-in count). Opening a group lists its rows, and groups expand and collapse like folders. The flat plug-in list is gone. Group rows are not favourites and are not drag sources.
- Samples is a tree of the configured sample folders, read from disk: each folder opens in place and nested folders indent under their parents. The Dashboard's Samples page still lists every sample flat, through `BrowserSource::sample_files()`.
- A sample folder that has been deleted (or is no longer a folder) is an unavailable `missing` row: it is never a file, cannot be dragged or starred, and a click or double-click on it does nothing. It can still be removed in Browser Settings.
- Search: the first keystroke of a search session reads the section once into a `SearchIndex` (every row below the top level, folders and files, flattened, each with the folders above it as its context). Further keystrokes filter that index in memory, so typing does not read the disk again. The index is dropped when the search is emptied, and rebuilt when the section or the Files folder changes; it is also dropped when a sample or Files folder is added, removed or rescanned.
- Search results are one flat list. Each row names its real location after its detail, for example "WAV  1 KB  ·  lib / Drums / Kicks".
- Search limit: `SEARCH_ROW_BUDGET` is 20000 rows (it was 3000), the same cap as the sample scan. When a library is larger, the list says "Only the first 20000 items are searched: narrow the search." instead of hiding matches silently. The notice is drawn under the list, not over a row.
- Category menus list every category of the section, not only of the rows expanded: Samples offers the folders its samples sit in (from the cached sample scan), Instruments and Effects offer every built-in and plug-in category. Collapsing a folder or group no longer drops the chosen category. Nebula Synth is in the category `Instrument`.
- Selection follows its row (by its kind and key) across rebuilds, instead of its row number, so the same row stays selected when rows above it open, close or sort.
- Sorting (A-Z, Z-A, category) applies to the siblings at each level, so children stay under their parent (`sort_siblings`). It applies in the sections with filters: Instruments, Effects and Samples.
- Templates, Demo Projects, Recordings, Home and Browser Settings stay flat, because they have no real folder data.
- Not built, because the product has no such data or feature: a "Plugin presets" category (YamAarStudio cannot browse or load plug-in presets; only UI-scale, tune and tempo presets exist), and an Add folder / Sync bar at the foot of the Browser (those controls live on the Dashboard and in Plugin Manager; the Browser's Settings section adds sample folders).
- Tests: `crates/yamaar-gui-tests/tests/browser_tree.rs` (20 tests: collapsed content hidden, search with folder context, the search index read once per session, the 20000-row limit and its notice, a timing print for a 20500-row library, category menus with collapsed groups and after collapsing, the built-in synth category, selection stability, the notice position under the list, missing sample folders on disk, vendor and built-in groups, group sorting, the sample tree read from disk, sibling-preserving sort); `crates/yamaar-gui-tests/tests/browser_missing_root_shell.rs` (1 test: click and double-click on a missing sample folder through the app); `yamaar-app/tests/project_view.rs` updated for the Samples tree (the flat `sample_files()` is still asserted).
- Verified: `cargo fmt --all -- --check` exit 0; `cargo clippy --workspace --all-targets -- -D warnings` exit 0; `cargo build --release -p yamaar-app` exit 0; `xvfb-run -a cargo test --workspace --no-fail-fast` exit 0 (363 test binaries, 2752 passed, 0 failed, 1 ignored). No manual GUI check has been done.

## Audio drag & drop, import performance, plug-in and Mixer-FX drop loading (uncommitted working-tree change)
- Root cause of the slow audio import: `assets::audio_info` had no per-call cache, so every lookup (refusal checks, clip-length reads, asset creation) re-decoded a compressed file from scratch. A long synthetic MP3 (3.5 MB, 219 s) took ~18 s to decode every single time it was asked about; a short one (237 KB, 14.8 s) took ~1.1-3.4 s for 3 calls. Fixed with a per-asset metadata cache keyed by canonical path + file length + mtime (`InfoCache`, `cached_info`/`remember_info`), plus `prewarm_audio_info` (one background probe thread per not-yet-cached file, de-duplicated) and `audio_info_pending`/`audio_info_ready`. After the fix, a repeat lookup of the same file is sub-millisecond; `yamaar-app/tests/audio_info_cache.rs` (5 tests) proves the single-decode behaviour, correct cache invalidation on file replacement, and that prewarming never blocks on a missing file.
- Waveform generation (the Audio Editor's real decoded peaks, separate from the cheap deterministic envelope the timeline itself paints) was already off the UI thread and already serialized to one decode job at a time (`StudioShell::start_wave_decode`, single-slot `audio_wave_rx`) with a per-asset cache (`audio_waves`); audited and confirmed with new regression tests rather than changed: `crates/yamaar-gui-tests/tests/waveform_cache_shell.rs` (a clip's wave decodes in the background and arrives; a second clip sharing the same asset is served from the cache on the very next pump with no new job; only one decode job ever runs at a time).
- New `yamaar-ui/src/app/drop_target.rs`: the single place that decides what a Browser drag would do at a point (`drop_target_at`), shared by the live placement-indicator preview and the actual drop action, so they can never disagree. Audio/MIDI files drop on the timeline (snapped, shared Clip ID, Beat Lab lane placements bind to the matching category Studio Track per ADR-0018); built-in effects and hosted plug-ins drop on a Studio Mixer slot or a Beat Lab stand-alone Insert strip and join that shared channel's existing chain — never creating a new Studio Track, Mixer Insert or Insert for the drop itself; an instrument plug-in is refused on anything but a MIDI track; an effect is refused on a Folder/Master-less strip and on a Beat Lab Playlist Track body (with a message pointing at the Mixer).
- Fixed a real bug found via a failing drag test: `BrowserItem::drag_description()` had no case for `kind == "plugin"`, so installed/hosted plug-ins were never draggable from the Browser at all. Added the missing branch.
- `BrowserSource`/`FsSource` gained `prewarm_audio`/`audio_pending` so selecting or starting to drag an audio row kicks off the metadata probe in the background instead of blocking the click.
- Plug-in loading from a drop goes through the existing `PluginRequest::Add` host queue (no new loading path); a failed load (missing binary) leaves no partial Insert/track state. Only VST3 hosting exists in this repository (Linux only, `yamaar-plugin-host`); no AU/CLAP support was added or claimed.
- New `crates/yamaar-gui-tests/tests/drag_drop_fx_shell.rs` (14 tests): sample drag onto a Studio Audio track and onto a Beat Lab lane (shared id, correct category binding, no extra track), the placement indicator over an accepting vs. refusing row, background prewarm during a held drag, drops refused on a Folder strip / a Playlist Track body / the wrong track kind, a built-in effect dropped on a Studio Mixer slot and on a Beat Lab Insert strip (chain grows once, visible in both modes, undo/redo, persists through save/reload), an instrument vs. effect plug-in drop producing the correct `PluginRequest::Add`, a plug-in refused on a Beat Lab Insert strip, a failed plug-in load leaving no partial state, and a dropped Reverb proven to actually change rendered audio (bypass/remove restore the dry signal exactly, `validate::validate` empty throughout).
- JUCE was read only as reference; no Rust behaviour was changed to match it in this pass.
- Verified: `cargo fmt --all -- --check` clean, `cargo clippy --workspace --all-targets -- -D warnings` clean, `cargo test --workspace --no-fail-fast` (xvfb-run) 361 binaries / 2731 passed / 0 failed / 1 ignored, `cargo build --release -p yamaar-app` OK.

## Shared Studio / Beat Lab architecture (uncommitted working-tree change)
- New ADR-0018 (owner decision): a clip placed on a Beat Lab lane is shown by a category Studio track (first usable Audio / MIDI / Pattern track, or one new track before the Master, in the same undo step). It supersedes the Unassigned lane placement of ADR-0001/ADR-0004 only. Lanes alone still make no Studio track and no Mixer Insert; `DeleteInsert` clears routing and keeps tracks and clips; no file-format change (v22).
- `yamaar-ui`: `StudioApp::bind_lane_clip_to_studio_track` and `new_studio_track` (`app/add_track.rs`), called from every lane placement path; `next_track_id` also reads the other mode's rows.
- Load migration (`lanes::bind_legacy_lane_clips`, called from `load_project`): older lane clips with no track are bound to category Studio tracks with the same ids; clips without a lane, other kinds and clips a track deletion left Unassigned (new clip key `keptUnassigned`) stay Unassigned. Tests: `crates/yamaar-model/tests/legacy_lane_clip_binding.rs` (3), `beat_lab_lanes_ui.rs` (migration on load; Studio track strip deletion with undo/redo in both modes).
- Tests: `beat_lab_free_lane_add_shell.rs` and `beat_lab_lanes_ui.rs` expectations changed from "Unassigned" to the ADR-0018 binding (the superseded rule); 6 new tests in `beat_lab_lanes_ui.rs` (no track/Insert from lanes, shared identity and move, shared delete with undo in both directions, Insert routing and DeleteInsert, save/load).

## Beat Lab Free Playlist add-clip menu (uncommitted working-tree change)
- `app/arr.rs`: on any Beat Lab Playlist lane, the first one included, "Add audio clip here" and "Add MIDI clip here" are enabled, as JUCE's `freeLane` (`laneAtY > 0`) enables them. Audio also enables Import, as in JUCE.
- A lane placement is Unassigned (`track_id = -1`) on the clicked lane at the snapped beat with the Insert length, and no Studio track is created. This follows the recorded Rust decision (ADR-0001/0004, `beat_lab_lanes_ui.rs`).
- Intentional difference from JUCE, recorded in ADR-0004 (clarification) and `docs/user-guide/BEAT-LAB.md`: JUCE plays a lane clip through a usable Studio track and refuses without one. Rust keeps lane clips Unassigned, as ADR-0001/0004 decide. Not a gap to close without a superseding ADR.
- Import (Studio Mode and Beat Lab lanes alike, `import_audio_file` in `app/menu_ui.rs`) refuses a missing file ("Import failed: the file does not exist: ...") and a file the decoder cannot read ("Import failed: ... is not a readable audio file. Nothing was placed."), with no clip, no track and no undo step. JUCE's `importAudio` refuses the same cases with a status message and a warning dialog; Rust shows the status line only. Unsupported extensions keep the existing "Cannot import ..." message.
- Tests: `crates/yamaar-gui-tests/tests/audio_import_refusal_shell.rs` (6 tests, both modes: corrupt, missing, unsupported type, supported name the decoder cannot read, valid file, refusal leaves an earlier clip alone).
- Browser double-click and drag-and-drop of a file-backed sample (a `sample` item with an absolute path) go through the same check in `add_audio_clip` (`unreadable_file_message` / `unreadable_audio_message`, `app/browser_ui.rs`). A missing, corrupt or undecodable file places no clip and no undo step. Built-in, demo and generated sources have no file path and are not checked, so they place as before.
- Tests: `crates/yamaar-gui-tests/tests/browser_audio_refusal_shell.rs` (6 tests, real Browser double-click and drag in both modes: valid file, corrupt and undecodable file, a file deleted after listing, and a generated source).
- Tests: `crates/yamaar-gui-tests/tests/beat_lab_free_lane_add_shell.rs` (12 tests) through the real menu and input path, including Import from the lane menu, the corrupt-file refusal and the last tail lane.

## Beat Lab Snap and Insert combos (uncommitted working-tree change)
- `app/studio_click.rs`: the arrangement's Snap and Insert combos open in Beat Lab as well as Studio Mode, as in JUCE, where `BeatLabArrangementView : SongEditor` inherits `snapBox` and `insertBox`. Both modes store into the same `studio.snap_index` / `insert_index`.
- `app/tooltips.rs`: the Snap tip (JUCE's `snapBox` tooltip text) shows in both modes. The Insert tip stays Studio-only, because JUCE's Insert box sets no tip.
- Tests: `crates/yamaar-gui-tests/tests/snap_insert_combo_shell.rs` (6 tests). Option choice, a dragged clip landing on the chosen grid, and the tip run in both modes. The add-menu tests run in Studio Mode here; the Beat Lab lane path is in `beat_lab_free_lane_add_shell.rs`.
- Known gap: JUCE's double-click on empty space adds a clip (`ArrangementView.cpp`, `mouseDoubleClick`); Rust has no such gesture in either mode.

## DAW-wide tooltip system, remaining coverage (uncommitted working-tree change)
- Closes the gaps the previous tooltip entry listed as not covered. New resolvers, all reusing the existing `tooltip.rs` engine and `tips.rs` catalog with no duplicated hit-test logic: `plugins_tip` + `hosted_panel_tip` (`app/browser_ui/plugins_page.rs`) for the Plugins tab's chain cards, a hosted plug-in's generic panel, and the built-in effect editors' own controls; `tune_tip` (`app/browser_ui/tune.rs`) for YamAar Tune's editor; `notes_tip` (`app/notes_ui.rs`) for the Notes panel; `browser_settings_tip`, `audio_pop_tip`, `audio_inspector_tip` and `pluginmgr_tip` (new, in `app/tip_panels.rs`) for the Browser Settings page, the Audio Editor's pop-overs and inspector pages, and the Dashboard's Plugin Manager page; `mixer_graph_tip` (`app/mixer_graph_ui.rs`) for the mixer routing graph overlay.
- `app/tooltips.rs`: `tip_target_at` now checks the Mixer Graph overlay and the floating editor window before the normal Studio/Dashboard dispatch (both take over the whole pointer); new `floating_tip` resolves the floating window's own tab strip (factored out of `editor_zone_tip` into a shared `tab_strip_tip`, used by both) plus every editor-content resolver. `tip_moved` no longer bypasses tip resolution while in the floating window. `tip_context` grew four more state bits (floating view, Mixer Graph open, Notes open, an Audio Editor pop-over open) so a stale tip under a resting pointer is replaced rather than left showing.
- Fixed paint order: `draw_tooltip` moved out of `app/overlays.rs` to the end of the Studio screen's draw (`app.rs`, after `draw_notes`), so the tip is never hidden behind the Mixer Graph, the sends panel or the Notes panel; `draw_floating` (`app/floating.rs`) now also paints its own tip, in the floating window's local coordinates.
- Docs: `docs/architecture/TOOLTIPS.md`, `IMPLEMENTATION-STATUS.md` and `KNOWN-LIMITATIONS.md` updated to move these areas from "not covered" to covered.

## DAW-wide tooltip system (uncommitted working-tree change)
- New engine `crates/yamaar-ui/src/tooltip.rs`: JUCE `TooltipWindow` behaviour (600 ms delay; a tip stays while the pointer stays on its control; another control's tip replaces it at once; 500 ms re-show window; press, wheel and window leave dismiss; a context number prevents stale tips after a screen, page or panel change); the original plate (`lookandfeel::draw_tooltip_box`, extracted from `draw_tooltip`); measured word wrap up to 400 px and 8 lines, `\n` line breaks; JUCE `getTooltipBounds` placement kept inside the window and moved off the control it explains.
- New text catalog `crates/yamaar-ui/src/tips.rs` (descriptions grouped by area; header tips show the user's current shortcut keys).
- `app/tooltips.rs` rewritten and `app/tip_panels.rs` added: resolvers for the header, icon rail, tool bar, editor panel, clip bar, ruler and navigation, track headers, Studio Mixer and sends, Beat Lab Mixer Inserts, Beat Station, Device tab, MIDI Editor, Audio Editor, Browser, Render page, Settings and Dashboard. `StudioApp::describe_at` returns a control's description also with tips switched off. `StudioApp::header_button_rects` now gives the track R / M / S rectangles to both the click and the tip. The floating editor window shows no tips.
- `ui.rs` (retained toolkit) uses the shared delay (was 500 ms, now 600 ms) and placement. The shell hides the tip on `MouseLeave`.
- Tests: `tooltip_shell.rs` `moving_pressing_and_menus_hide_the_tip` now expects a 1 px move on the same control to KEEP the tip (the reference behaviour; it expected it to hide). The old unit test `wrap_breaks_at_spaces` in `app/tooltips.rs` was replaced by `lines_break_at_spaces_and_on_newlines` in `tooltip.rs` with the same cases plus more. New: engine unit tests in `tooltip.rs` and `crates/yamaar-gui-tests/tests/tooltip_coverage_shell.rs`.
- Docs: new `docs/architecture/TOOLTIPS.md`; GUI-ARCHITECTURE, IMPLEMENTATION-STATUS, KNOWN-LIMITATIONS, MIXER and STUDIO-MODE guides updated.

## ADR-0016: Sample channel playback blocker fixed in the asset loaders (uncommitted working-tree change)
- Root cause: `load_assets`, `load_assets_live`, the live lazy loader (`project_view/engine.rs`) and the `yamaar-plugin-run` loader decoded only assets some clip uses. A Sample channel's asset has no clip, so its file was never read and the channel rendered silent in the real application. The engine tests passed only because they put audio buffers into the renderer by hand. Until this change the claim that "Add to Beat Station" plays the sample was not true of the application.
- Fix: new `yamaar_model::assets::sample_channel_assets` (also used by `referenced_assets`); the four loaders now read an asset when a clip OR a Sample channel uses it. Frozen-track assets are still not read (that is unchanged behaviour), and an asset nothing uses is still skipped. Missing and undecodable files are still reported in the load report and play as silence.
- Verified on Linux only (`xvfb-run -a`): new `crates/yamaar-app/tests/sample_channel_playback.rs` (7 tests: project made with `AddSampleChannel` -> `load_assets`/`load_assets_live` -> offline and shared renderers; audible output; live/offline frame parity; clip assets still load; missing and invalid files fail safe) and the whole `yamaar-app` suite. UNVERIFIED: the `yamaar-plugin-run` loader change (not compiled after the edit), macOS, Windows, and a listening test in the real audio device path.

## ADR-0016: sample voice in live and offline render, and Dashboard "Add to Beat Station" (uncommitted working-tree change)
- Engine: `rack::plan` emits a `SampleHit` for every step of a sample channel; `offline::build` resolves each distinct asset off the audio thread (missing asset: a warning naming it and a silent channel, never a panic), converts a different sample rate with `resample_hq`, and `Renderer::render_live` mixes the cropped, trimmed hit with no allocation, lock or I/O. Live and offline share that one function, so they cannot drift. Every hit plays at its native pitch: the optional root note is stored but **not** used to pitch-shift (decision 3, pitched playback, is not implemented).
- Dashboard: **Add to Beat Station** now adds the chosen sample as a Sample channel of the open project. A file the host cannot read is refused by name and nothing is added; with no project open it says so. A file the project does not list yet is registered and its channel created by the new atomic `ProjectCommand::AddSampleChannel` (an asset nothing uses is pruned at the next view sync, so listing it as a separate first step lost it); a file already listed is reused through `AddChannel`. One undo removes the channel and a newly listed asset. `BrowserSource` gained `audio_info` (default `None`).
- Tests: `yamaar-engine` `rack::tests` and `tests/sample_channel_render.rs` (3); `yamaar-edit` `add_sample_channel_lists_the_asset_and_makes_the_channel_as_one_undoable_step`; `yamaar-gui-tests` `dashboard_features` (5 new cases replace `an_add_to_beat_station_request_says_the_engine_cannot_play_samples`, which asserted the old "not available" message the feature removes). Run on Linux under `xvfb-run -a`: `dashboard_features` 39/39, `architecture` 5/5, `control_audit` 9/9, `yamaar-edit` 43/43, `yamaar-ui --lib` 184/184, and the earlier full workspace run (2,370 passed, 0 failed) which pre-dates the UI change; `cargo clippy -p yamaar-edit -p yamaar-ui -p yamaar-app -p yamaar-gui-tests --all-targets -- -D warnings` and `cargo fmt --all -- --check` clean. The full workspace suite was **not** re-run after the UI change. Nothing was run on Windows or macOS.
- Not implemented: a missing-file marker on the rack channel itself (only the engine warning and the refusal at add time exist), a sample-channel editor for start/length/gain/root, and root-note pitching.

## ADR-0016 accepted: Beat Station sample channel, model/format layer (uncommitted working-tree change)
- Accepted ADR-0016 and implemented its format, model and typed-command decisions (1, 2, 6, part of 7): a rack channel can now be `source == "sample"`, storing an asset id, start/length (frames), linear gain and an optional root pitch, written as project version 23 — only once a sample channel actually exists, never as a blanket bump (`yamaar_project::migrate::TARGET_VERSION` stays 22 for an ordinary save). `MAX_KNOWN_VERSION` is now 23.
- `rack::add_channel` validates the asset id against the project's own asset list and refuses (atomically, no history entry) an empty or unknown one; `assets::referenced_assets` now keeps a sample channel's asset alive even when no clip plays it. A new `SetSampleParams` command edits start/length/gain/root; undo/redo is exact for free through the existing generic Delta mechanism, no new code needed.
- Not implemented: the audio-thread sample voice, live/offline render parity, sample loading/caching/missing-file handling, and the Dashboard's "Add to Beat Station" wiring — still the largest and highest-risk part of the ADR, left for a dedicated pass.
- Tests: new cases in `yamaar-model` (`rack.rs`), `yamaar-edit` (`tests/manager.rs`), and `yamaar-project` (`migrate.rs`), plus a correction to an existing migrate.rs test whose "newer than known" version input coincided with the new 23 once it became a known version. Full workspace `cargo check --tests`, targeted test suites and `cargo clippy --workspace --tests -- -D warnings` all clean; `cargo fmt --all -- --check` clean.

## Dashboard remediation: H (responsive layout) re-investigated and found architecturally blocked (uncommitted working-tree change)
- Traced why no window-width parameter exists anywhere in the Dashboard's draw/hit-test code: `yamaar_ui::studio::MIN_VIEWPORT = (1480.0, 720.0)` is a deliberate, already-tested floor on the *logical* viewport every layout function reads (`crate::studio::vw()`/`vh()`, set from `UiLayout::compute` in `crates/yamaar-ui/src/viewport.rs`). A real window narrower than 1480 px reduces render scale instead of ever reporting a narrower logical width, specifically so controls are scaled rather than hidden or overlapping (its own doc comment states this). `app::dashboard_surface()` applies the same scale-the-whole-design approach to the Dashboard.
- This means the breakpoints given for H (900/560 px for a tile grid, 760 px for Home's Recent/Pinned collapse) can never be reached by the running application's own layout code as things stand: implementing them would require either a Dashboard-only exception to `MIN_VIEWPORT` (a product inconsistency with the Studio screen) or lowering the floor itself, which is cross-cutting and carries the documented risk (hidden/overlapping Studio controls) the floor exists to prevent.
- Documented in detail in `docs/status/KNOWN-LIMITATIONS.md` ("Dashboard: no width-responsive column collapse") and `docs/status/DASHBOARD-PARITY.md`. Left for owner review rather than silently reversing a separate, already-tested architectural decision; no source behaviour changed by this entry.

## Dashboard remediation: Projects library folder, C-b (uncommitted working-tree change)
- Dashboard Settings gained a "Projects library folder" control (Choose.../Clear) that persists a user-chosen folder and feeds it into the Dashboard's project discovery (Home and Open Project), without ever touching Browser Recent's history-only list. JUCE has no equivalent (its Projects folder is fixed), so this is a Rust-only enhancement; see ADR-0017 for the reasoning and scope.
- `BrowserSource` gained `library_root()`/`set_library_root()` (default no-op); `FsSource` persists the path (`browser.txt` tag `L`) and scans it non-recursively for `.yamaarproject` files, deduplicated against the recent list and the existing sibling-folder discovery.
- Tests: `browser_source.rs` (persistence across a restart, discovery, a missing folder gives an empty list not an error); `dashboard_features.rs` (`the_projects_library_folder_is_chosen_discovered_and_cleared_without_touching_recent`, exercising the real file-dialog flow through the shell); `control_audit.rs`'s full-button audit updated for the two new actions.
- This closes the item the previous entry below listed as "never approved, out of scope" — that scope has now been established and documented (ADR-0017), and the feature is implemented and tested.

## Dashboard remediation: theme picker hex input and doc corrections (uncommitted working-tree change)
- Theme picker (G): an editable hex field (`AARRGGBB`) next to the drag-based saturation/value square and hue strip, so a colour can be typed directly. Enter applies a valid value; an invalid one is refused with a message and keeps editing; Escape cancels. Tested in `dashboard_themes.rs` (GUI).
- Documentation (K): corrected `DASHBOARD-PARITY.md` rows that said PLANNED/Not present for work the source already implements and tests: `.yamtheme` save/import/export/apply/delete, the colour pickers, and the Compact/Comfortable row density. The width-based column collapse below 760 px remains genuinely not implemented (no width parameter exists anywhere in the Dashboard draw/hit-test pipeline) and is now described accurately rather than conflated with the density question.
- Not done: responsive column collapse (deferred — architectural, needs width threaded through the whole Dashboard layer); the C-b library-root proposal (never approved, out of scope); the Beat Station Sample Channel (ADR-0016 not accepted).

## Dashboard remediation: folder label and Channel Rack cap (uncommitted working-tree change)
- Studio Status folder line (C-a): "Open project folder" when a project is open, "Settings folder" otherwise, and "not available" when neither is known. The old "Projects folder" label named a folder that was not a Projects library (JUCE's Projects folder is fixed; Rust has no library root). The disk line now reads "Disk (folder below)". The working-directory fallback is removed. No discovery, history, pinning or recovery behaviour changed.
- Channel Rack (D): the creation cap is 64 channels (was 32), matching the JUCE reference. Existing projects with more than 64 channels load, validate, edit and round-trip with every channel kept; the channel count is no longer a validation problem. Channel 65 is refused without changing the project. Project format stays 22; no migration. ADR-0013 amendment added.
- Tests: `rack_caps_data_safety.rs` (33, 64 and 65 channels; exact round trip; refusal without mutation); `studio_status.rs` (folder-line states); `dashboard_status_page.rs` (label).

## Dashboard remediation: recent projects and latency (uncommitted working-tree change)
- Recent projects: the Browser's Recent section lists only the recent history. The other project files found in the folders of recent projects are a separate list (`discovered_projects`) that only the Dashboard shows, after the recent ones, without duplicates.
- Studio Status latency: read from the open stream at each one-second refresh (not copied when the stream opened). Each figure is labelled measured by the device (ALSA), estimated from the buffer size (WinMM, CoreAudio, manual), initializing (no figure yet; zero is never shown as a latency), or not available. The Audio page no longer says every figure is "as reported by the device"; it shows only the output figure's source (Studio Status), and its copy of the figure refreshes only when the device or settings sync runs, not every second.
- Tests: the Phase E separation tests in `browser_source` and `dashboard_ui`; latency state and wording tests in `studio_status`; a pump test for measured and estimated sources. WinMM and CoreAudio edits are type-checked with `check-foreign-backends` only (UNVERIFIED at runtime).

## Dashboard remaining features (uncommitted working-tree change)
- Quick Access: all seven JUCE actions are configurable and listed in the JUCE order. Import MIDI opens a file dialog and adds its MIDI tracks; Start Mastering leaves the Dashboard and selects the Master track (not compared with the original's destination). Create Beat and Create MIDI's clip remain not built.
- Templates page: name, tempo (20 to 300 BPM), time signature (the eight JUCE choices), and metronome, which reach the new project through `TemplateSettings`. Custom templates: save the current project, list, use, and delete after a Yes / Keep confirmation; files live in the configuration folder's `templates` directory. Key and scale and the "CUSTOM TEMPLATE" marker are not built. Unused preview types were removed; thumbnails are not built.
- Quick Start: all seven actions and descriptions on one card.
- Samples: search, category and view filters, favourites and recent use (saved in `dashboard-preferences.json`), Show file, Add to Beat Station (at that time reported that the engine could not play samples; superseded, see the ADR-0016 entries above), add, remove-last and rescan of sample folders, and scrolling. The recent list keeps 30 entries (was 12), shared with the Browser.
- Studio Status: three cards (Audio, MIDI, System) refreshed every second; Linux reads `/proc` and `df`; the parsers are unit-tested in `crates/yamaar-app/src/studio_status.rs`.
- Interface: UI scale step and automatic switch (new `ZoomManual` request); Browser-panel-open-at-start saved (not yet applied at start).
- Stem export batches are recorded by their folder in Last Export (not covered by a test).
- Tests: `crates/yamaar-gui-tests/tests/dashboard_features.rs` (20 tests); `control_audit.rs` (Open Project now lists projects, Browse asks for a file; the Continue fixture starts from a template project; page-button categories for the new actions); `dashboard_behaviour_shell.rs` and `dashboard_parity_shell.rs` helper calls updated for the new state. Expectations were updated to the JUCE behaviour, none removed.
- Not done or not verified: Create Beat pattern, Create MIDI clip, template key and scale, the CUSTOM TEMPLATE marker, thumbnails, the browser-open-at-start effect on start, stem export test, pixel comparison beyond Graphite Home, Windows and macOS.

## Dashboard behaviour audit and implementation (uncommitted working-tree change)
- Home button: the eighth rail button, directly below Settings, opens the Dashboard. The project, its tracks and its path are unchanged; *Back to Studio* returns. (It was drawn before but could not be clicked.)
- Startup: **Show Dashboard on Startup** is saved as `showOnStartup` in `dashboard-preferences.json` (default on). On: the Dashboard opens over a new, unsaved Empty Project. Off: the most recent project that still opens comes back; recovered copies are not used at start; a damaged last project opens the Dashboard with a notice. A file given on the command line still opens as before.
- Recent projects, Continue and Enter in the search field: the list shows only files that exist. Opening one asks first when there are unsaved changes, like New Project; a missing file gives a notice and replaces nothing.
- Settings page: the Dashboard's eleventh entry, as in the original, embeds the Studio's own settings panel (all six sections; the same settings and controls; no About section). It stays on the Dashboard; it no longer opens the Studio side panel.
- Dashboard Settings page (its own page): the startup switch; seven Home card switches; five Quick Access switches; the recent count (3 to 30, default 8); the layout choice (Comfortable / Compact, stored); eleven favourite-section switches, which move sections to the top of the navigation; and *Unpin all*.
- Pinned Projects: a Pin button on each Recent row; the Pinned card opens a project and is saved. Recent Activity: records opened, saved and exported projects, newest first, fifty kept, eight shown. Last Export: a finished mix export is recorded; *Show in folder* is enabled only for a successful export whose file exists and opens the folder that holds it. Stem exports are not recorded yet.
- Continue Last Project: keeps the workspace when a project is in use (saved, dirty or with tracks); otherwise opens the newest recent project; with no recent project it says so.
- High contrast: a switch on the Interface page; saved as `highContrast` and applied to the palette at start.
- Interface page: a theme card with the five colour themes. The choice is saved as `themePreset` and read back at start; the Studio Settings and View > Theme choices save it too.
- Samples page: lists the samples of the sample folders, selects one (it plays, as in the Browser), and has Play and Stop. Loading a sample into the project is still a drag from the Browser's Samples list.
- Tests: `crates/yamaar-gui-tests/tests/dashboard_behaviour_shell.rs` (15 tests: Home, startup on/off, damaged and missing projects, preference round trip, recent list, unsaved-changes question, templates, the Settings page, theme, samples). `crates/yamaar-gui-tests/tests/dashboard_parity_shell.rs` (11 tests: pins, activity log cap, Last Export and Show in folder, Home cards and Quick Access, recent count limits, favourites, high contrast, saved-file round trip and damaged values, Unpin all). `control_audit.rs` uses real project files for the recent-row case, expects Settings to stay on the Dashboard, and expects the Dashboard Settings switches to stay on the Dashboard. `dashboard.rs` compares the Graphite Home page with the original capture (mean difference 1.53, threshold 2.0).
- Not done: Quick Access Import MIDI and Start Mastering; Create Beat's pattern and Create MIDI's clip; template settings and custom templates; Samples favourites and folder management; Studio Status device details; UI scale and language on the Interface page; stem exports in Last Export; pixel comparison beyond the Graphite Home page. Windows and macOS were not run.

## Documentation rebuild (this change; documentation only)
- Rebuilt the documentation tree: root `README.md`, `AGENTS.md`, `VISION.md`, `CONTRIBUTING.md`, `CHANGELOG.md`; `docs/` reorganised into getting-started, user-guide, architecture, development, testing, platforms, decisions, status and legal, with an index at `docs/README.md`.
- Checked commands, binary names, crate names, paths and symbols against the source; documented the real binary name (`yamaar-gui`) and removed the invalid `--bin yamaar_gui`.
- Removed superseded or duplicated documents from the active tree (checkpoint reports, JUCE parity audits, traceability tables, the old master-architecture and campaign folders, evidence logs, archives). A complete backup is kept outside the repository.
- **No application source, test, manifest, lock file or project format was changed; nothing was compiled or tested for this change.**

## Campaign 11.1: stabilization and external verification closure
- Fixed the X test harness (`yamaar-test-x11`): unusable displays (live-pid lock) are skipped at once, stale locks and sockets of dead servers are cleaned and reused, early Xvfb exit is detected, the server is stopped with SIGTERM. Root cause of the two editor failures and of a fourth failure found by the serial run. 3 regression tests.
- Fixed the handoff test that asserted a scheduling outcome (how many blocks a slow reader sees); the tear/reorder assertion is unchanged; added a deterministic test.
- Win32 window owns its state through a raw pointer freed in `Drop` after `DestroyWindow` (S-6, 3 source-audit tests). macOS shared-memory creation hardened (S-5: bounded EEXIST retry, checked arithmetic, size verified). Windows/macOS runtime: not run.
- `platform_report` now separates cross-check, build, link, headless launch, window launch, runtime tests and hardware. `scripts/verify_external.sh` / `.ps1` collect evidence for Windows/macOS.
- `callback_bench` records per-block context switches, page faults and host steal for every over-budget block; investigation in `docs/CAMPAIGN_11_1/BENCHMARK_INVESTIGATION.md`. Removed `chrt -f 50` from the recommended procedure (real-time throttling artefact).
- New reports in `docs/CAMPAIGN_11_1/`: failure root cause, security closure, benchmark investigation, external verification, licence decision, VST3 provenance.

## Campaign 11: cross-platform compile-check, S-5 / S-6, Beat Station scrolling, real audits (ADR-0015)
- Windows (msvc) and macOS (aarch64, x86_64) workspaces now type-check with 0 errors / 0 warnings (compile-check only; nothing linked or run). Fixed five cfg / portability defects it found (test-support and warnings).
- S-5: macOS shared block is a `shm_open` object whose fixed size is verified at runtime (`Mapping::protection()`); S-6: Win32 `wndproc` no longer holds `&mut Shared` across re-entrant calls (source-audit test). Neither verified on the real OS.
- Beat Station: vertical scrolling of channel rows and pattern-chip overflow (wheel, scroll bar, edge markers, follow-selection); caps 64 / 32 kept (engine not tested beyond them).
- Benchmark harness records thread CPU time per block; 10 repeatable runs; 5 of 40 000 blocks of 4 x 40 effects over budget, cause unresolved.
- cargo-audit and cargo-deny run for real (0 findings; 24 workspace crates, no third-party). `deny.toml` added. VST 3.8 SDK is MIT (Campaign 10 note was outdated).
- Real audio hardware and third-party VST3: not run (none available). Docs: docs/CAMPAIGN_11/, MASTER_ARCHITECTURE/CAMPAIGN_11_AUDIT.md.

## Campaign 10: security, resource, platform and release-candidate verification (ADR-0014)
- Fixed S-1 (high): a plug-in worker could shrink the shared file and crash the host with SIGBUS; the block is now a sealed memfd. Fixed S-2: the shared file was world-readable. Fixed S-4: poison-tolerant catalog lock.
- Memory budget now respects cgroup limits on Linux; Windows / macOS queries added (not compiled). The 512-parameter limit of the hosted-plug-in panel is gone; refusals at 64 patterns / 32 channels are reported in the UI.
- Tests: `truncate.rs`, `hostile_ipc.rs`, `lifecycle_leaks.rs`, `rack_caps_data_safety.rs`, `data_safety_c10.rs`, capacity and parameter-panel tests; benchmark gained p50.
- Docs: ADR-0014, MASTER_ARCHITECTURE/CAMPAIGN_10_AUDIT.md, docs/CAMPAIGN_10/ (security, platform matrix, benchmark, dependency / licence audit, build and run). Linux only; nothing verified on Windows, macOS, hardware or third-party plug-ins.

## Campaign 9: no fixed limits, undo ownership, plug-in lifecycle, callback benchmark (ADR-0013)
- Removed the 512-track / 16-send / 32-effect limits and the hidden caps behind them (menu ranges, insert chain, Beat Lab lane and graph-node caps, silent data truncation). Growth is fallible (`try_grow`); history is byte-budgeted.
- Demo history is bounded by memory, cleared on mode transitions; unsaved project changes become a recovery copy before the project is replaced.
- Fixed: a hostile plug-in worker could stall the audio thread through an implausible W_DONE counter.
- Tests: `no_fixed_limits.rs`, `demo_history_shell.rs`, `rt_lock_audit.rs`, remote lifecycle and hostile-counter tests, `callback_bench.rs`; `platform_report` example for Windows / macOS evidence.
- Linux only; Windows, macOS, real audio hardware and third-party plug-ins not verified.

## Campaign 8: legacy mirror elimination (ADR-0012)
- The view-to-manager mirror is gone. Clip, note, track, asset, settings, raw-key and Beat Lab edits reach the ProjectManager as typed, validated, atomic commands derived from the gesture (`derive`, `apply_derived`); one gesture = one named undo step; refusals leave the project untouched and are reported.
- Host edits (recording, freeze, bounce) use `edit_checked`; non-history housekeeping uses `maintain`. `load` / `replace` bump an epoch so a stale view cannot overwrite newer state.
- macOS input hand-off is a lock-free ring now (written on Linux, not run on a Mac). Simulated device-loss-during-recording test added.
- Tests: `gesture.rs` (15), `gesture_commands_shell.rs` (7), `legacy_mirror_elimination.rs` (4), `recording_device_loss_shell.rs`, handoff stress tests; several undo tests strengthened (zero unnamed steps).
- Docs: ADR-0012, MASTER_ARCHITECTURE/CAMPAIGN_8_AUDIT.md (completion matrix).

## Campaign 7: ownership migration (part), audio recovery, hardening, release preparation
- Typed commands (ADR-0010): `SetTempo`, `SetMetronome`, `SetCountIn`, `SetMidiReplace`, `SetTrackMidiRouting`, `SetTrackAudioInput`, `RenameTrack`, `SetTrackColour`; the header tempo box, Metronome button, Record menu, MIDI routing menu, track rename / colour / Mute / Solo menu items use them. One action = one undo step.
- Fixed: after undo / redo of a tempo, Metronome, count-in or MIDI-replace change the view kept the new value and the next mirror re-applied it (`show_model` now refreshes those header fields).
- Fixed (ADR-0011): a device that stayed listed but refused to open was never retried; after a failed reopen only the notes-only stream returned, not the project's engine. Retry every 2 s, project engine restored.
- Fixed: `yamaar-shm` `read_event` / `read_point` underflowed on a block with zero event / point room.
- Tests: manager command test, `mirror_migration_shell.rs` (3), device loss with a project open (2), `yamaar-shm/tests/hostile.rs` (3), fuzz generator extended + duplicate / dangling id test; benchmark of the live callback (`bench` prints `callback |` lines).
- Docs: corrected stale "NOT implemented" module headers and two false status messages; CAMPAIGN_7_AUDIT.md, ADR-0010, ADR-0011, RELEASE_SIGNING_AND_INSTALLERS.md (guidance only), CHECK_ON_MAC_AND_WINDOWS.md section 8.

## Campaign 6: hosted inserts, Mixer Graph persistence, point-level automation, Init Mode, audits
- Hosted VST3 plug-in add is the typed `AddHostedEffect` (validated, one exact undo step); an instrument stays first in the chain.
- Mixer Graph: folder membership (`SetTrackParent`, Folder mode) and saved node places (`SetGraphLayout`, Move mode, root key `mixerGraph`).
- Automation points: Add / Move / Delete / SetCurve commands; a moved point keeps its curve shape.
- Init Mode specified (ADR-0009) and implemented: `creationMode`, `SetCreationMode`, "New Project" default template; isolation enforced by a source-scan test.
- New tests: RT allocation with side-chain / Tune / bus routing, device loss repeated + vanished device, v20-v22 migration with new keys, deterministic fuzzing of project files and random command sequences, 10,000-edit history bound. Valgrind memcheck on shm and VST3 host tests: 0 errors.
- Fixed stale UI text ("Stems are not implemented", "MIDI recording ... not implemented"). Full audit: docs/MASTER_ARCHITECTURE/CAMPAIGN_6_AUDIT.md.


## Campaign 5: typed effects/automation, Mixer Graph, lane commands
- Effect chain (Add/Remove/Move/SetEffect, SetSidechain) and automation lanes (SetAutomation) are typed ProjectManager commands for every built-in-effect GUI action; automation recording/editing reaches the project through one validated chokepoint (`reconcile_automation`). Hosted (VST3) insert creation is still authored by the view.
- "Delete track and its clips" (typed DeleteTrackAndClips): one undo step restores track, clips and assets.
- Unassigned content: routing menu in the browser list (typed assign commands).
- Mixer Graph: View > Mixer Graph overlay (crate module `mixer_graph`), connections made with typed commands, loops and invalid routes refused by the project's own validation (dry run on a scratch ProjectManager).
- Beat Lab lanes: rename, colour, icon, Mute, Solo, Move, Delete are typed commands (SetLaneHeader, MoveLane, DeleteLane, SetClipLane); each is ONE undo step with exact project text restored (test `lane_menu_actions_are_typed_commands_with_exact_undo_and_redo`). `SetLaneHeader` pins only clips whose lane would shift and copies no legacy track header, so the saved text matches the interface write-back.

## Roadmap D-G checkpoint
- `ProjectManager` (yamaar-edit): transactional typed commands, Undo/Redo, immutable `Arc<EngineSnapshot>`; typed ids in yamaar-model. Not yet the GUI's owner.
- Delete Insert (right-click an Insert strip header), model DeleteInsert/DeleteClip with exact inverses, Linked Copy / Make Unique for pattern clips.
- Fixed: undo of a clip re-route could drop a stand-alone Insert's settings; undo of a clip delete now restores the clip's asset and place in the list; a reopened audio stream after a driver error now tells the user.
- Test double: `ManualBackend::stream_error`.

## Roadmap B-E checkpoint
- Unassigned Content area in the browser Home page (list, select/preview, drag or double-click to assign, Beat Lab lane move).
- Model-level `delete_insert` / `delete_clip` with exact inverses (not yet wired to UI).
- Sidechain loop-detection regression tests.

# CHANGELOG

## Round 2 (2026-12-09)
- Beat Lab: clips placed on a lane are Unassigned (`track_id = -1`); no hidden processing Pattern track, no refusal of audio; they play to the Master, survive save/load and undo/redo. Studio track delete parks its clips as Unassigned. Tests and docs reconciled (see MASTER_ARCHITECTURE/IMPLEMENTATION_STATUS.md).

## Master Architecture P1/P2 (2026-12-09)
- Lane Mute / Solo are project state in every workspace (ADR-0002); `Project::beat_lab_active` replaced by the runtime `lanes_bypassed` (isolated renders).
- Shared Mixer Inserts keep their strip until the last clip leaves (ADR-0003 defect fix); `yamaar_model::routing` (Assignment, resolution report, cycle checks).
- Deleting a Studio track keeps its clips as Unassigned content that plays to the Master; Undo/Redo restore (ADR-0004).
- Project format v21: `yamaar_project::migrate`, first-save confirmation with `.v<N>.bak`, new projects are v21 (ADR-0006).
- Docs: `docs/adr/`, `docs/MASTER_ARCHITECTURE/` (incl. IMPLEMENTATION_STATUS.md with what is NOT done).

## Rust-only cleanup: C++ test-fixture generators removed
- Removed the 8 C++ generator programs that produced golden reference data (`gen_fx.cpp`, `gen_resample.cpp`, `gen_spec.cpp`, `gen_region.cpp`, `gen_synth.cpp`, `gen.cpp` (warp), `gen_ops.cpp`, `gen_mixer.cpp`). Their history stays in git. The `.f32` / `.txt` outputs they produced are kept unchanged; the Rust reference tests read those files and do not run or need any compiler.
- Updated the Rust test and module comments, the warp fixture README and the README so they no longer point at the removed files or tell anyone to compile them. JUCE source-path provenance (`Engine/Effects.cpp` etc.) is kept on purpose: it names the read-only specification.
- Checked: no Cargo manifest, `build.rs`, `cc`/`cmake` crate, CI step or runtime `Command` invokes a C or C++ compiler. The workspace has no third-party crates.
- Not C/C++ but still non-Rust, kept as tooling: `scripts/check_platform.sh`, `scripts/check_platform.ps1`, `tools/compare_captures.py`.

## Final remaining work: stand-alone Insert automation, double-click typing, a lane-row routing bug (this pass)
- Stand-alone Insert Write-mode fader / pan automation (`crates/yamaar-ui/src/app/insert_automation.rs`, JUCE scenario `phase6_3g_insert_strip_records_automation_in_write_mode_and_clear_is_one_undo_step`): Automation Write on + the transport playing records a Beat Lab Mixer fader / pan move into the Insert's own lane (`InsertUi::volume_auto` / `pan_auto`, saved as the channel record's `"automation"` / `"panAutomation"` raw keys - the same keys a Studio track's own automation uses, so the existing offline-render curve building and the live engine's virtual Insert strips already honour it, with no engine change). Automation Read on + Write off still applies the move and shows a status message naming the Insert and the parameter ("Insert 7 volume follows its automation during playback..."), mirroring `sends.rs::set_send_level`'s pattern. A right click on the fader / pan opens "Clear fader / pan automation" (enabled only when that lane has points); clearing is one undo step per lane. A mapped Insert (the strip of a Studio track) and ordinary Studio tracks are never touched by any of this, matching the JUCE scenario. The fader / pan draws a small dot when it carries its own automation (`mixer.rs`: `StripState::{fader_auto,pan_auto}`); a stand-alone Insert has no arrangement row, so this is a presence indicator, not a full draggable timeline lane (documented in `docs/KNOWN_LIMITATIONS.md`, not claimed as more). Tests: `gui-tests/insert_automation_shell.rs` (7 tests: nothing recorded off/stopped, fader recording + undo, pan recording, Read-mode message, clearing both lanes independently with undo, a mapped Insert stays untouched, save/reload + offline-render round trip with no Insert warning).
- Insert selector double-click-to-type (`app.rs::mouse_down`, JUCE `InsertSelector::mouseDown`'s click-count check): a fast second press on an Insert selector while its own click menu is open (from the first press's release) now opens the "Type a number..." box directly instead of picking from that menu; the existing single-click menu and the mouse wheel are unchanged. Implemented as a narrow check gated on the selector's own popup being open right now (not a generic timing-based double-click dispatch, which turned out to be vulnerable to a stale last-click position left over from an intervening click the popup had already consumed - two pre-existing tests regressed when that approach was tried and were restored by using the narrow check instead). Tests: two new cases in `gui-tests/beat_lab_inserts_shell.rs` (Audio Editor clip selector, Channel Rack channel selector).
- Fixed a Beat-Lab-mode bug: `StudioState::studio_tracks` holds synthetic lane rows while Beat Lab is shown (the real Studio tracks are parked in `inactive_rows` during the swap), so any code reading `self.studio.tracks` expecting real tracks silently saw lane rows instead. This broke the Insert "+ Sends" menu's Return-track list and the Channel Rack's "route to track" menu (which listed only "Master", filtering every real track out by an id-range check that lane rows' synthetic negative ids never pass) whenever Beat Lab was open. Fixed with a new `StudioState::studio_track_rows()` helper that returns whichever side currently holds the real tracks, used by both call sites. Test: `the_rack_route_menu_in_beat_lab_lists_the_projects_real_tracks` in `gui-tests/beat_lab_inserts_shell.rs`.
- `docs/BEAT_LAB_G04_MATRIX.md` updated: row 8 (double-click typing) and row 41 (Insert write-mode automation) to DONE; rows 28 and 87's stale "editing is refused (M3)" notes corrected to reflect M3 having already been completed in an earlier pass. New totals: DONE 22, MISSING 0, N/A 6, PARTIAL 17, UNVERIFIED 85 (130 total). The 85 UNVERIFIED scenarios and the wider G08+ roadmap were not reviewed in this pass; see the final report for what was and was not covered.

## Beat Lab Mixer Inserts and G04 matrix (G02 completion pass)
- Beat Lab Mixer Inserts are functional: strips bound to the project model (select, fader, pan, Mute, Solo, R arm, chain bypass), sparse unlimited strips with scrolling, Insert selectors on clips, Channel Rack rows and the Audio Editor, `beatLabInserts` / `outInsert` mapping with repair of invalid, duplicate and out-of-range values, Insert automation playback, undo/redo, save/load, legacy open.
- Live meters on Insert strips: a stand-alone Insert's strip shows the meter of the engine's render-only strip (`inserts::standalone_strip_id`). Tested headless with fed peaks; a real audio device was not used.
- Insert selector click menu (JUCE `InsertSelector::showMenu` items: No insert, used numbers, next free, neighbours, Type a number). A pick is one undo step. Double-click typing is NOT implemented.
- Rack channel Insert selector: the mouse wheel steps its number as one undo step.
- `docs/BEAT_LAB_G04_MATRIX.md`: all 130 JUCE Beat Lab scenarios listed with a status and Rust evidence (DONE 20, PARTIAL 18, MISSING 1, UNVERIFIED 85, N/A 6).
- NOT done: effect and send editing of a stand-alone Insert in the Mixer UI; write-mode Insert automation and automation lanes; double-click to type.

## Repository clean-up
- FLAC reader: the sample capacity hint from a corrupt STREAMINFO header is bounded by the input size (a damaged file aborted the `codec_matrix` test with a 256 GB allocation request on a host with tight overcommit).
- Removed four byte-identical or mislabelled screenshot copies (`docs/evidence/08ay/shots/{double-midi,real-midi}.png`, `docs/evidence/08at/shots/settings-general.png`, `docs/evidence/screenshots/07-scrolled-browser.png`); every other evidence file is kept because the docs cite those folders.
- `fake_worker` sandbox tests: spawn retries on ETXTBSY (a parallel-run race in test setup; the test passed alone but failed once in a full release run).

## Beat Lab playlist lanes
- Beat Lab Mixer Inserts: model rules (clip `insert`, track `insertNumber`), save/load, offline render routing through the Insert strip (tests). UI wiring pending. Asset lifecycle: unused audio assets removed after each edit (tests). Status stays PARTIAL.
- Beat Lab lanes: browser audio drop onto a lane, runtime `beatLabResolvedClips` memory, legacy header copy of name and colour, track icon key saved only when chosen (six drawable icons), track icon round-trip unit test. Status stays PARTIAL: no pixel comparison with the original and the Beat Lab Beat Station / Piano Roll / Mixer are not ported.
- Beat Lab shows lane rows instead of Studio tracks (`yamaar-ui/src/lane_rows.rs`, `app/beat_lane.rs`): lane header menu (Rename, Mute, Solo, Move, Colour, Icon, Reset name, Delete), header buttons and drag, "Track N" names that follow the row, an empty tail of lanes.
- Pattern placement on lanes (Pencil, menu, Beat Station Place, chip drop) and audio placement; the processing track followed `processingTrackFor` (hidden Pattern track made when needed, Audio placement refused when no Audio track exists). [SUPERSEDED 2026-12-09: no processing track any more, see ADR-0001/0004 and docs/BEAT_LAB_LANES.md.]
- Model: clip / track / root lane keys (format 17), `yamaar_model::lanes`, runtime `Project::beat_lab_active` [SUPERSEDED: lane Mute / Solo now apply in every workspace, ADR-0002]; engine: lane Mute / Solo apply only in Beat Lab (`offline.rs`, `rack.rs`).
- Project mapping and undo: `project_view::{apply_ui_shown, lanes_from_project}`, mode-invariant undo snapshots (`Mix`), `StudioState::{inactive_rows, parked_clips, lane_baseline}`.
- Legacy clips copy their track's name and colour into the lane header when they first get a lane (JUCE decision 8).
- The Beat Station tab and chip drag now work while Beat Lab is shown. Tests: `beat_lab_lanes_ui.rs` (17), `beat_lab_lane_playback.rs` (5); `mode_switch_integrity.rs` changed on purpose (Beat Lab rows are lanes; a lane Mute is not a track Mute). Status PARTIAL, see `docs/BEAT_LAB_LANES.md`.

## JUCE to Rust parity pass
- Nebula Synth (stage A) in the engine: 12 parameters, 32 voices, Poly/Mono, sustain, CC7/10/11, pitch bend, PolyBLEP oscillators, TPT filter; rendered for MIDI tracks with a Synth card (`crates/yamaar-engine/src/nebula.rs`, `docs/NEBULA_SYNTH.md`). No UI path to add a card yet.
- Replaced a test that asserted the placeholder's silence with one that asserts the real instrument is audible.
- New audit `docs/JUCE_RUST_FEATURE_PARITY_AUDIT.md` and roadmap `docs/JUCE_RUST_IMPLEMENTATION_ROADMAP.md`.

## Codec phase
- AAC LTP (single channel), MP3 intensity stereo, ALAC 1-8 channels and 20/32-bit uncompressed, AIFF 8-bit and AIFF-C (float, sowt, raw, G.711).
- ffmpeg-referenced fixtures for WAV, AIFF, MP3, AAC, ALAC, CAF; damaged-stream fuzz fixed an AAC reserved-codebook panic and an ALAC oversized-frame allocation.
- New docs/CODEC_STATUS.md. HE-AAC SBR/PS remains unsupported.

* Full implementation pass: Notes panel, working menu items, DSP effects and region-edit reference tests, MIDI Editor note editing (tools, move/resize/marquee, clipboard, transpose, nudge, quantize, grid menu). See `docs/FULL_IMPLEMENTATION_REPORT.md`.

* Timeline and Master Bus completion (see `docs/archive/TIMELINE_MASTERBUS_PARITY_AUDIT.md`, `docs/archive/TIMELINE_MASTERBUS_COMPLETION_REPORT.md`): Freeze / Unfreeze / Bounce in place (new track or replace clips) / Cancel render with the frozen-track edit block. New: `yamaar_engine::track_render`, `Track::{freeze_clip_id, freeze_clips, set_freeze, clear_freeze, is_frozen, can_freeze}`, frozen handling in `Renderer::build`, `TrackView::frozen`, `TrackRenderRequest`, shell `freeze.rs`. Master bus tests `master_bus.rs`. No existing test was changed or removed.

* Sidebar completion (see `docs/SIDEBAR_COMPLETION_REPORT.md`): FLAC (own encoder), MP3 and OGG (user's ffmpeg) export; real waveform in the sample preview; MIDI channel / Send clock / Thru; language selector and pack mechanism (English only, `docs/LANGUAGES.md`); Files breadcrumbs; auto-save switch + interval with recovery copies; Plugin management section in Studio Settings (same manager as the Dashboard); Windows / macOS dialog commands and dialog error handling; preview and test tone on the selected output device; loop tests. Tests changed on purpose: the "no Studio plugin section" expectations (`state.rs`, `settings_panel`).

* CP10a: sidebar parity with the JUCE `SideBrowser` (see `docs/SIDEBAR_TRACEABILITY.md`). Rail: Projects / Instruments / Effects / Samples / Browser each open their page, a second press collapses the panel to its rail (`side_w()` replaces the 325 px literal everywhere), collapse chevron, upper-case page titles. Projects page: New, Open... (file dialog), Save (asks for a name first), Save as..., recent projects (kept in the settings folder). Instruments / Effects: installed third-party plug-ins are listed, "Add to selected track" button, double click and menu add them (the old \"not built yet\" message is gone), sort and category chips (also on Samples). Preview player: Loop. Files: starts at Home / Desktop / Documents / Music. Render: "Browse..." folder dialog. Settings: "Play test tone", "Show tooltips", "Keep a backup (.bak)". New `yamaar_app::file_dialog` (zenity / kdialog on their own thread). Test change: the Render test helper also scrolls up (the page is one row taller). NOT done: FLAC / MP3 / OGG, sample waveform, MIDI channel / clock / thru, language, Files breadcrumbs.

* CP09q: plug-in system completion (see `docs/archive/CP09Q_TRACEABILITY.md`). Plugin Manager: built-in effect rows, "Browse..." folder dialog, mixer card double-click opens the editor. MIDI: plug-in output of CC / pitch bend / pressure / program change (legacy CC-out events) in and out of process, bounded and restart-safe; MIDI clip program changes (`programChanges`, scheduling, seek/loop chase, PDC shift); program names and a `<` `>` selector (`getParamStringByValue`, `CMD_VALUE_STRING`); latency text in the Plugins header and the Device row. `yamaar-shm` link VERSION 3: output event area, futex doorbell (`W_BELL`, `W_WAITING`; idle worker CPU 10 % -> 0.75 %), side-chain key area per slot (`write_key` / `read_key`), `W_KEY_CHANNELS`, `W_KEY_CAPABLE`. Hosted VST3 effect side-chain: `Instance::set_sidechain`, `Prepared::{key_channels, key_bus, key_capable}`, `process_with_key`, `HostBlock::key`, `HostedFx::has_key_input`, `Effect::sidechain_source`, "SC:" button in the plug-in panel; a wide auxiliary bus no longer makes a plug-in fail to prepare. Fixture: `YamAar Test Ducker` (class count 3 -> 4; scan and crash-suite expectations updated on purpose), Synth echo / program state / program names. Docs: platform audit, third-party audit, real-time repeat measurements.

* CP09k: hosted parameter automation (see `docs/archive/HOSTED_AUTOMATION_TRACEABILITY.md`). UI lanes keyed by the plug-in's parameter id (`AutoParam::Effect` with `param` = id; `EffectLane` unchanged), made from the parameter panel (click the name), listed in the track's Automation menu (ids 10000 / 11000), recorded by Automation Write from panel sliders (`record_hosted_param`, `Drag::HostedParam` held detection), saved and loaded as `automation[].paramId` for `plugin` effects. Engine: hosted lanes send every breakpoint at its exact sample offset (`host_lane_points`: hold pre-jump value, 16-frame filler, 64 points per parameter per block; host queue `INPUT_POINTS` 16 -> 64) and are read at the timeline position of the audio the plug-in receives (`FxSlot::lane_shift`, fixes late automation of plug-ins with latency, in-process and out-of-process). Fixture Gain keeps 256 points per block (was 32).
* CP09j: generic parameter panel for hosted plug-ins in the Plugins tab (see `docs/archive/PARAMETER_PANEL_TRACEABILITY.md`). New `yamaar-ui` module `hostparams` (rows, hit-test, drawing), `HostedView::params`, `StudioState::hosted_scroll`, `Drag::HostedParam`, `PluginRequest::SetParam`, `StudioApp::dragging`; shell fills the list from `PluginRegistry::parameters`, applies `set_parameter`, refreshes visible values (~4 Hz, not while dragging) and, after the gesture, tells the controller (`PluginRegistry::sync_parameter`, `PluginProcessor::sync_controller`, `CMD_SET_PARAM` in `yamaar-shm` and the worker) so the plug-in's own editor agrees. Tests: unit, headless app test through the real worker, in-process and out-of-process controller sync.
* CP09i: the plug-in's own editor window on X11 (see `docs/archive/EDITOR_TRACEABILITY.md`). New `yamaar_plugin_host::vst3::{editor, x11_host}` (`EditorFactory`, `Editor`, `EditorHandle`; host `IPlugFrame` + `IRunLoop`; a top-level X window opened with dlopen'd Xlib), IPlugView / IPlugFrame / IRunLoop declarations in `abi.rs`; `PluginProcessor::{open_editor, close_editor, editor_open}` for the in-process and the out-of-process backend (`CMD_EDITOR_OPEN/CLOSE`, `W_EDITOR` in `yamaar-shm`, handled in the worker); `PluginRegistry::{open_editor, close_editor, editor_open}`; UI `PluginRequest`, insert menu entries "Open plug-in editor" / "Reactivate plug-in" for hosted inserts; fixture Gain editor (real X child window, fd handler and timer through the run loop); new test-support crate `yamaar-test-x11` (Xvfb + probe).

* CP09h: mixer insert workflow for hosted plug-ins (see `docs/archive/MIXER_INSERT_TRACEABILITY.md`). `yamaar_ui::studio::{HostedView, hosted_tag, hosted_id}`, `TrackView::{hosted, fx_id_floor, hosted_at, insert_label, next_hosted_id}`, `StudioApp::add_hosted_insert`; `PmAction::AddToTrack` and the page's "Add to selected track" button; `yamaar_plugin_engine::{hosted_summary, HostedSummary, PluginRegistry::problem, Catalog::refresh}`; `yamaar_app::plugins::ensure`; `write_inserts` keeps hosted effects by identity (`plugin:<effect id>`) and makes new ones through the scan-list gate.

* CP09g: Dashboard Plugin Manager page (see `docs/archive/PLUGIN_MANAGER_UI_TRACEABILITY.md`). New `yamaar_ui::pluginmgr` (state / layout / painting / input), `yamaar_app::plugin_manager::PmHost`, `PluginManager::{open_default, can_scan}`; Dashboard page 3 is now drawn and interactive. Adding a plug-in to a track from the page: NOT PORTED.

* CP09f (core): out-of-process live plug-in audio (see `docs/archive/CP09F_TRACEABILITY.md`). New package `yamaar-shm` (shared memory + link layout); `yamaar-plugin-worker audio` mode; `yamaar_plugin_engine::{RemoteProcessor, RemoteSettings, Backend, choose_backend, locate_worker, BackendStats}`; `PluginProcessor::{poll_health, restart, backend_stats}`; `ParamHandle::detached` / `ParamBridge`, `MidiEvent::{to_words, from_words}`, `ParameterDesc::{encode_line, decode_line}` in the host. Dependency guard extended for `yamaar-shm`.

* CP09e (partial, back end only; see `docs/archive/PLUGIN_ENGINE_TRACEABILITY.md`): `yamaar_plugin_engine::manager` (plug-in manager back end: status list, search, favourites, recent, enable/disable enforced by `Catalog::set_disabled`, custom folders, scan job with real progress) and `yamaar-plugin-run manager ...`; `MidiKind::{ControlChange, PitchBend, ChannelPressure, PolyPressure}` through the plug-in's `IMidiMapping` (host `prepare` reads it; unmapped controllers counted in `EventStats::unmapped` / `EntryReport::unmapped_events`); `HostEventKind` and `Renderer::live_midi`; `NoteEvent::{Cc, Bend, Pressure, PolyPressure}` and `device_host::controller_event` (device -> hosted instrument); hosted automation points every 32/69 frames (was 256); fixture Synth parameters + `IMidiMapping`. NOT done: UI, editor windows, out-of-process audio (CP09f), live/sidechain PDC, Windows/macOS, third-party tests. Test changes: `instance_params.rs` now expects the Synth's three parameters; allocation counters in `instance_midi.rs` are per thread.
* CP09d: hosted VST3 plug-ins in the mixer (see `docs/archive/PLUGIN_ENGINE_TRACEABILITY.md`). New package `yamaar-plugin-engine` (library + program `yamaar-plugin-run`); new `yamaar_engine::{hosted, pdc}` (`HostedFx`, `PluginProvider`, graph-aware delay compensation, `Renderer::{new_with, new_shared_with, live_event, extend_for_hosted_tails}`, `render_project_with`, `run_export_with`); `yamaar_plugin_host::vst3::params::ParamHandle`, `Instance::{param_handle, tail_samples}`; `yamaar_app::plugins`; `yamaar-audio-io` routes the live keyboard to a hosted instrument and no longer leaks a renderer when the parking list is full. Live processing is IN-PROCESS: a crashing plug-in can crash the application (out-of-process audio is CP09f). No UI (CP09e). Fixture: the Latency plug-in reports a 4800-frame tail. Test fix: the allocation counter in `instance_process.rs` is now per thread.
* CP09c: plug-in worker process (see `docs/archive/PLUGIN_WORKER_TRACEABILITY.md`). New package `yamaar-plugin-worker` (program `yamaar-plugin-worker`); `yamaar-plugin-sandbox` is now the safe client/protocol library (`protocol`, `crc`, `client`, `scan`, `store`, `cli`) with the program `yamaar-plugin-scan`; fixture crash modes in `yamaar-test-plugins` (`crashmode`, only with `--cfg yamaar_variants`). No change to `yamaar-plugin-host`'s public API, the application, the UI or the engine. Crash isolation, NOT a security sandbox.
* CP09b: plug-in hosting stage 2 (see `docs/archive/PLUGIN_INSTANCE_TRACEABILITY.md`). New `yamaar_plugin_host::{vst3::{instance, prepare, process, params, state_io}, state, base64, project_ref, midi}`; fixture plug-ins gain real processing, parameters, state, MIDI and a configurable latency.

* CP09a: plug-in hosting stage 1 (see `docs/archive/PLUGIN_HOST_TRACEABILITY.md`). New `yamaar_plugin_host::{vst3::abi, vst3::module, scan}` and crate `yamaar-test-plugins`.
* CP08ct: Dashboard Tutorials & Updates and About pages (see `docs/archive/DASHBOARD_PAGES_TRACEABILITY.md`). New `yamaar_ui::dashboard_pages`; `StudioApp::wheel` scrolls Dashboard text pages.
* CP08cs: Mixer OUT box menu (see `docs/archive/MIXER_OUTPUT_TRACEABILITY.md`). New `yamaar_ui::app::track_output`, `PopupKind::TrackOutput`.
* CP08cr: Tooltips on the mixer OUT box and meter; `StripGeometry::{output, meter}`.
* CP08cq: Tooltips on the Sends editor rows.
* CP08cp: Tooltips on the channel route button and the mixer strip input / arm; `mixer_strip_at` shared by click and tip.
* CP08co: Dashboard Interface page with "Show tooltips", saved in `dashboard-preferences.json` (see `docs/archive/DASHBOARD_INTERFACE_TRACEABILITY.md`). New `settings_io::{load,save}_show_tooltips`.
* CP08cn: Tooltips on Beat Station channel rows and steps (`app/tooltips.rs`).
* CP08cm: Tooltips (see `docs/archive/TOOLTIP_TRACEABILITY.md`). New `yamaar_ui::app::tooltips`; `header_button_at` shared by the track header click and the tip.
* CP08cl: Several live MIDI tracks hear the input at once (see `docs/archive/MIDI_MULTI_TRACEABILITY.md`). `NoteTarget::set_tracks` with per-track filters; the UI hands over every armed / monitoring MIDI track.
* CP08ck: "Play the MIDI input without arming (monitor)" for MIDI tracks (see `docs/archive/MIDI_MONITOR_TRACEABILITY.md`). `app/midi_routing.rs` item 890, `settings_ui::live_midi_track`, `project_view` writes `monitorInput` of MIDI tracks.
* CP08cj: Volume / Pan entries of the track menu's Automation sub menu follow the original (text, order, create-with-a-point, status lines); see `docs/archive/AUTOMATION_MENU_TRACEABILITY.md`.
* CP08ci: The shown automation lane is saved (see `docs/archive/LANE_VIEW_SAVED_TRACEABILITY.md`). `project_view::read_lane_param` / `write_lane_view`.
* CP08ch: Double click on a pattern chip = rename, on the empty chip strip = new pattern (`rack_double_click`, `open_rename_pattern`).
* CP08cg: Dragging a pattern chip onto the arrangement (see `docs/archive/PATTERN_DRAG_TRACEABILITY.md`). `Drag::PatternChip`, ghost, `pattern_chip_drag` / `pattern_chip_drop`.
* CP08cf: `patternOffset` of cut pattern clips (see `docs/archive/PATTERN_OFFSET_TRACEABILITY.md`). `project_view` reads / writes it for pattern clips; left trim wraps it (`wrap_pattern_offset`).
* CP08ce: A pattern track has no Solo button and no Mixer strip (see `docs/archive/PATTERN_TRACK_STRIP_TRACEABILITY.md`). `TrackHeaderState::show_solo`, `StudioState::strip_rows`, `mixer_strips` skips pattern tracks.
* CP08cd: Pattern chip right-click menu (see `docs/archive/PATTERN_CHIP_TRACEABILITY.md`). New `yamaar_ui::app::pattern_chip`, `PopupKind::RackChip`, `RackState::move_pattern`; renaming a pattern renames its clips; deleting one removes its clips.
* CP08cc: Send and insert-parameter lanes under the track (see `docs/archive/SEND_EFFECT_LANE_TRACEABILITY.md`). `AutoParam::Send / Effect`, `app/lane_menu.rs`, nested popup sub menus (`Popup::item_at_deep ...`), `StudioState::lane_title`; the "Send to" ids of the Sends sub menu are now 4000+.
* CP08cb: Pattern clips on pattern tracks (see `docs/archive/PATTERN_CLIP_TRACEABILITY.md`). New `yamaar_ui::app::pattern_place`; `rack::plan` honours the pattern track's mute.
* CP08ca: Add pattern track (see the addendum in `docs/archive/ADD_TRACK_TRACEABILITY.md`). `NewTrack::Pattern`, `TrackView.is_pattern`, `TrackKind::Pattern` written for new pattern tracks; no arm button on return / pattern tracks.
* CP08bz: MIDI input device / channel filter (see `docs/archive/MIDI_INPUT_TRACEABILITY.md`). `MessageSink` now gets the input position; new `yamaar_app::midi_input_filter`, `NoteTarget::set_filter`, `StudioState.midi_inputs`, `MidiInPort`, `keyboard_midi_track`.
* CP08by: Add track / return track / Minimize-Expand all, "Sends" track submenu, "New return track + send" (see `docs/archive/ADD_TRACK_TRACEABILITY.md`). New `yamaar_ui::app::add_track`; `PopupKind::AddTrack`; return tracks saved as TrackKind::Return; test-dir race fixed in `pianoroll_lane_shell.rs`.
* CP08bx: Sends editor and send-level automation recording (see `docs/SENDS_TRACEABILITY.md`). New `yamaar_ui::sends_editor`, `app/sends.rs`, `TrackView.sends / is_return / no_sends`, `SendView`, `Target::Send`, `Drag::SendLevel`, `project_view::write_sends`.
* CP08bw: MIDI clips played to the MIDI output (see `docs/archive/MIDI_PLAYBACK_OUT_TRACEABILITY.md`). New `yamaar_engine::midi_out`, `Renderer::attach_midi_out / drain_midi_out / release_midi_out`, `yamaar_audio_io::MidiOutRing`, `LiveControl.midi_out`, `EngineBridge::drain_midi_out`, `DeviceHost::send_playback`.
* CP08bv: MIDI output (see `docs/archive/MIDI_OUTPUT_TRACEABILITY.md`). `OutputHandle`, `MidiBackend::open_output` (ALSA, WinMM, CoreMIDI, Scripted), `Track.midi_channel / midi_output`, `app/midi_routing.rs`, `yamaar-app::midi_out` (`MidiOut`, `Held`), `DeviceHost` output forwarding.
* CP08bu: effect-knob automation recording (see the addendum in `docs/archive/AUTOMATION_WRITE_TRACEABILITY.md`). `TrackView.effect_lanes`, `EffectLane`, `project_view::read_effect_lanes / write_effect_lanes`, `Target::Effect` in `app/automation_write.rs`.
* CP08bt: piano roll controller lane (see `docs/PIANO_ROLL_LANE_TRACEABILITY.md`). New `yamaar_ui::pianoroll_lane`, `app/piano_lane.rs`, `StudioState.piano_lane / piano_custom`, `PopupKind::PianoLane`, `StudioApp::piano_lane_down`.
* CP08bs: Automation Write (see `docs/archive/AUTOMATION_WRITE_TRACEABILITY.md`). New `yamaar_ui::autorecord`, `app/automation_write.rs`, header button + mode menu (`PopupKind::AutomationMode`), `HeaderState.auto_write / auto_mode`.
* CP08br: the built-in synth follows the sustain pedal and CC7 / CC10 / CC11 (see `docs/archive/MIDI_CONTROLLER_PLAYBACK_TRACEABILITY.md`). New `yamaar_engine::synth_controls`; the "controllers not implemented" render warning is removed.
* CP08bq: MIDI controller events (see `docs/archive/MIDI_CONTROLLERS_TRACEABILITY.md`). `yamaar_model::ControlEvent`, `Clip.controls`, `RecordedControl`, controller recording in `midi_recorder` / `MidiTap`, `ArrClip.controls` for undo and split.
* CP08bp: CI repair. `tests.yml` platforms no longer `experimental`; `ci.yml` foreign checks include `yamaar-midi-io`; billing cause documented (`docs/evidence/08bp/commands.txt`).
* CP08bo: Audio page latency text in the original's words, with input latency and "Open inputs: N" (see `docs/archive/AUDIO_LATENCY_TEXT_TRACEABILITY.md`). `device_host::latency_text`, `DeviceHost::note_capture`, `Recording::input_latency_frames`.
* CP08bn: Windows (WinMM midiIn) and macOS (CoreMIDI) MIDI input, WRITTEN not run (see `docs/archive/WIN_MAC_MIDI_INPUT_TRACEABILITY.md`). `yamaar_midi_io::{winmm_midi, coremidi, packed}`, feature `check-foreign-backends`.
* CP08bm: Windows (WinMM waveIn) and macOS (AudioQueue input) capture, WRITTEN not run (see `docs/archive/WIN_MAC_CAPTURE_TRACEABILITY.md`). New `yamaar_audio_io::handoff`, `capture::pcm16_to_f32`; `list_inputs` / `open_input` / `input_channel_names` in `winmm.rs`, `list_inputs` / `open_input` in `coreaudio.rs`.
* CP08bl: MIDI recording, overdub / replace (see `docs/archive/MIDI_RECORDING_TRACEABILITY.md`). `yamaar_model::recorded_midi`, `Settings.midi_replace`, `yamaar_engine::midi_recorder`, `yamaar_app::midi_recording`, `NoteTarget::set_tap`, Record menu items. 805 tests.
* CP08bk: Record menu "Show the recordings folder", header pre-roll button (see `docs/archive/RECORD_MENU_EXTRAS_TRACEABILITY.md`). `yamaar_app::reveal`, `TransportRequest::ShowRecordings`, `header::preroll_button`. 783 tests.
* CP08bj: capture channel names and more than 2 capture channels (see `docs/archive/CAPTURE_CHANNELS_TRACEABILITY.md`). `AudioBackend::input_channel_names`, ALSA max-channels query, `DeviceHost::capture_config`, `StudioState::input_channel_names`. 781 tests.
* CP08bi: free-disk-space check before recording (see `docs/archive/DISK_SPACE_TRACEABILITY.md`). `yamaar_audio_io::disk_space`, `Recorder::set_free_space_source / set_min_free_bytes`.
* CP08bh: recording undo (see `docs/archive/RECORDING_UNDO_TRACEABILITY.md`). `StudioApp::remember_for_undo`, `apply_ui_to_project_keeping` (removed clips kept for undo), `StudioShell.removed_clips`, call in `drive_recording`. 772 tests.
* CP08bg: punch in / out from the UI (see `docs/archive/PUNCH_TRACEABILITY.md`). `yamaar-ui`: `HeaderState::punch_on`, Record menu punch item, `toggle_punch`, `Hooks::STUDIO.record_options` (Options > Punch In / Out and Pre-roll now work). `yamaar-app`: `recording::StartAt` (replaces loose arguments of `Recording::start`), punch range and refusal text. Tests: 3 new, 1 old updated. No third-party crate.
* CP08bf: metronome, count-in, pre-roll (see `docs/archive/COUNT_IN_TRACEABILITY.md`). `yamaar-engine`: `metronome.rs`, `Renderer::enable_metronome`, `recorder::session::lead_in`, `deliver_pass` fix. `yamaar-audio-io`: `Command::FreeRun`. `yamaar-model`: `Settings::{metronome_on, count_in_bars}`. `yamaar-ui`: `app/record_menu.rs`, `HeaderState::{count_in_bars, preroll_on}`. `yamaar-app`: lead-in and free run in `start_recording`, settings sync in `apply_ui_to_project`. 20 tests. No third-party crate.
* CP08be: input monitoring (see `docs/archive/INPUT_MONITORING_TRACEABILITY.md`), written after reading `AudioEngine` (snapshot), `EngineCore::renderBlock` and `setTrackMonitor`. `yamaar-engine`: `monitor.rs` (`monitor_taps`, `wants_monitoring`), `Renderer::{enable_monitoring, has_monitoring, render_live}` (`render_chunk` unchanged). `yamaar-audio-io`: `monitor_ring.rs` (`MonitorRing`, `MonitorStats`), `LiveControl.monitor`, `LiveEngine` mixes the ring (also when stopped). `yamaar-app`: `RecorderFeed::with_monitor`, `DeviceHost::{open_monitor, open_capture_with}`, `EngineBridge::{set_monitor_inputs, monitor_ring}`, `studio_shell/monitoring.rs`. 25 tests. No third-party crate.
* CP08bd: live recording waveform (see `docs/archive/LIVE_RECORDING_TRACEABILITY.md`). `yamaar-ui`: `LiveRec`, `draw_live_recording`, `StudioState::{live_rec, set_live_recording}`. `yamaar-app`: `Recording::live`, shell feeds it every frame. Test: 1 in `recording_button.rs`; the 08bc offset test made robust. No third-party crate.
* CP08bc: Rec. offset row (see `docs/archive/REC_OFFSET_TRACEABILITY.md`). `yamaar-ui`: `Ctl::AudioOffset`, `offset_parts`, `Drag::SettingsStep` (hold repeat in `tick`), `SettingsRequest::SetRecOffset`, `AudioView.rec_offset`. `yamaar-app`: `DeviceHost::{record_offset, set_record_offset}`, `settings_io` `recordOffset` (+ `load_record_offset`; `save_audio_setup` takes the offset), offset used in `Recording::start`. The Audio page's note about inputs no longer says arming is not implemented. No third-party crate.
* CP08bb: track input choice (see `docs/archive/TRACK_INPUT_TRACEABILITY.md`). `yamaar-ui`: `TrackInput` in `TrackView`, `Studio.input_channels`, IN-box hit rectangle, `app/track_input.rs` (menu, `popup_entries` for tests), "Record input" in the track menu. `yamaar-app`: track input read / written in `project_view.rs`, `DeviceHost::input_channel_count`. Tests: 3 in `recording_button.rs`. No third-party crate.
* CP08ba: Record button (see `docs/archive/RECORD_BUTTON_TRACEABILITY.md`). `yamaar-ui`: `TransportRequest::Record`. `yamaar-app`: `recording.rs` (`Recording`, `ContinuousPosition`, `recordings_folder`), `studio_shell/recording.rs` (start / stop / takes to clips), `EngineBridge::transport`. Tests: `yamaar-gui-tests/tests/{recording_button.rs, support/mic.rs}` (the capture test double moved to `support`). No third-party crate.
* CP08az: recording session (see `docs/archive/RECORDING_SESSION_TRACEABILITY.md`), written after reading the record part of `AudioEngine` and `addRecordedTakes`. `yamaar-model`: Track `input_channel` / `input_stereo` / `monitor_input`, `recorded.rs` (`RecordedTake`, `add_recorded_takes`). `yamaar-engine`: `recorder/session.rs` (`recording_inputs`, `recording_latency`, `RecordingSession`, `LiveRecording`). No third-party crate.
* CP08ay: audio input (see `docs/archive/AUDIO_INPUT_TRACEABILITY.md`, 10 rows), written after reading `AudioSection` and the input part of `AudioEngine`. `yamaar-audio-io`: `InputCallback`, `InputStream`, `AudioBackend::open_input` (default: unsupported), `capture.rs` (`CaptureStream`, `Source`), ALSA capture in `alsa.rs` (shared `open_pcm`, `AlsaSource`), `Setup.input`, `Choice::Input`, `Resolved.input`, `ManualBackend.inputs`. `yamaar-app`: `recording_input.rs` (`RecorderFeed`), `DeviceHost::{choose_input_index, open_capture}`, `"input"` in `audio-device.json`. `yamaar-ui`: Input device box enabled with a popup (`SettingsRequest::SetInput`). Still no third-party crate; the only `unsafe` stays in `alsa.rs`.

* CP08ax: Recorder core (see `docs/archive/RECORDER_TRACEABILITY.md`, 18 rows), written after reading `Recorder.{h,cpp}`, `WavWriter.h` and `RecordingTests.cpp`. New `yamaar-engine/src/recorder/{mod,ring,writer,placement}.rs` (`Recorder`, `RecordInput`, `RecordedPass`, `RecordedFile`, `LiveView`, `place_take`) and `yamaar-media/src/wav_stream.rs` (`WavStreamWriter`). Still no third-party crate, no `unsafe`. Tests: `yamaar-tests/tests/recorder.rs` (14), `realtime_safety.rs` (+1), unit tests in the three modules. Not wired to a device or the UI yet.

* CP08aw: Render / Export (see `docs/RENDER_EXPORT_TRACEABILITY.md`, 22 rows), written after reading `RenderDialog.{h,cpp}`, `ExportPipeline.cpp`, `IAudioEngine.h` (export structs) and the names of the `ExportTests`. New `yamaar-engine/src/export.rs` (`ExportSettings`, `ExportControl`, `ExportOutcome`, `check_export_destination`, `run_export`, `FileFormat`); new `yamaar-ui/src/render_page/{state,layout,draw,textfield}.rs` and `app/render_ui.rs`; new `yamaar-app/src/export_summary.rs` and `gui/studio_shell/render.rs` (worker thread). `AppKey::{Left, Right, End}` added for text fields. `appmenu::Hooks::STUDIO.render = true` (File > Export / Render... enabled); header Render button and rail Render button open the page. `settings::draw::{wrap, draw_wrapped}` and `settings::layout::text_height` made `pub(crate)` for reuse. `yamaar-gui-tests` got path dev-dependencies on `yamaar-engine` and `yamaar-media` (workspace crates). Tests +55 (579 -> 634). Not ported: stems, folder chooser, lossy formats, free-space check.

* CP08av: real audio and MIDI devices (see `docs/archive/AUDIO_MIDI_DEVICES_TRACEABILITY.md`, 13 rows). `yamaar-audio-io`: `AudioBackend::{list_inputs, capabilities}` (defaults: none / `Unsupported`), `Capabilities`, ALSA input listing and rate / buffer probing (`snd_pcm_hw_params_test_*`, still dlopen, no crate), `devices::Manager` (list, selection validation, resolve with fallback, hot-plug merge keeping positions), `LiveSession::latency_frames`, `ManualBackend::capabilities`; example `list_devices`. New crate `yamaar-midi-io` (parser, `MidiBackend`, `MidiDevices`, scripted test double, ALSA raw-MIDI back-end in one unsafe file; example `list_midi`). `yamaar-app`: `device_host.rs` (`DeviceHost`, `NoteTarget`), `gui/studio_shell/devices.rs` (open / close / switch with rollback, hot-plug, per-frame note delivery), `settings_io` (`audio-device.json`, `midi-devices.json`), `EngineBridge::open_with(backend, …)`. `yamaar-ui`: `settings/devices.rs` views, new controls on the Audio and MIDI pages, `LiveNote` queue, armed-track rule and note release for the computer keyboard. Real windows now start the device layer; headless shells have none (pages keep the original's "not available" text). 579 tests. Hardware: none verified.

* CP08au: App menu bar (`AppMenu`), written after reading `AppMenu.{h,cpp}`, `MenuTests.cpp`, `Main.cpp`, `MainComponent::setupMenuHooks` and the menu-bar look-and-feel (see `docs/APP_MENU_TRACEABILITY.md`, 31 rows). New pure model `yamaar-ui/src/appmenu/{mod,help,tests}.rs` (six menus, command ids, enabled / ticked rules, shortcut text from the live key table, `shortcuts_text`), `app/menu_ui.rs` (open / switch menus, `menu_command`, message box), `lookandfeel::draw_menu_strip` + `menu_title_rects`, popup items with shortcut text. The shell shows a 28 px menu bar row above the workspace in real windows (`set_menu_bar`; the workspace stays 1480 x 900 and pixel-equal to the bar-less render apart from 14 anti-aliasing pixels of one level), routes the pointer, drains `MenuRequest` (quit, zoom). Disabled like the original's missing hooks: Open Project, Import Audio, Export / Render, Export MIDI, Browser / Notes panel, Plugin Manager, Punch / Pre-roll, Minimize / Maximize, Reset Layout. Edit > Delete shares one function with the Delete key. Settings > shortcut list now uses the same `shortcuts_text`. Window opens 28 px taller (workspace + bar). 522 tests.
* CP08at: (1) Evidence correction: `docs/evidence/cargo-test-debug.txt` / `cargo-test-release.txt` are CP06-era runs (249 tests) kept as history; fresh logs for the 08as tree are in `docs/evidence/08as/` (463 passed / 0 failed / 0 ignored / 0 filtered out, 87 result groups = 149 unit + 314 integration) and for 08at in `docs/evidence/08at/` (496 passed / 0 failed / 0 ignored / 0 filtered out; 171 unit + 325 integration). (2) Settings Panel implemented (see `docs/SETTINGS_PANEL_TRACEABILITY.md`): `yamaar-ui/src/settings/{chord,shortcuts,keyboard,state,layout,draw}.rs`, `app/settings_ui.rs`, rail Setting button opens it; General (UI scale + theme), Keyboard shortcuts (rebind / reset, saved to `shortcuts.json`), Computer MIDI keyboard page; `yamaar-app/src/settings_io.rs` (`shortcuts.json`, `ui-preferences.json`); the shell's keys now go through the shortcut table; UI zoom is saved and restored. Audio / MIDI pages only show the original's "engine not available" text. 496 tests.
## CP07 (in progress) — UI fidelity foundation

* CP08as: JUCE comparison round (appearance measured, features/behaviour from source). New `docs/JUCE_PARITY_MATRIX.md`. Behaviour: Home = return to start (`ShortcutCommand::ReturnToStart`, shared with the |< button), `yamaar-ui/src/uiscale.rs` ports the original's zoom rules (`UiScale.cpp`, values checked against `UiScaleTests`), `StudioShell::zoom_step` / `zoom_automatic` (Ctrl + / Ctrl - / Ctrl 0, status text as `ScaleController::statusText`). Not done: screen-size limit, saved zoom preference, window resize on zoom. 463 tests.
* CP08ar: measured against the 30 captures, the original's 1 px outlines (JUCE `drawRoundedRectangle`) sit ON the edge: half a pixel outside and half inside (border 78 over 37 / 16 -> rows 57 / 47), ours were drawn fully inside. New `Canvas::stroke_rounded_rect_on_edge` (unsnapped, centred stroke); used by the header LCD boxes, the clip-bar edit box and the editor-bar Hide / tab outlines (pixel-exact on the LCD border). Header gap 5.0 -> 4.4, toolbar 3.4 -> 2.9, whole 2.15 -> 2.08 (Graphite workspace). The same change made to every outline (global) was measured and rejected: rail / lower zones got worse because their outlines were fitted to the inside convention. Text-advance gap measured and documented (UI_FIDELITY_GAP_REPORT). 457 tests.
* CP08aq: live meters, part 2. (1) Header master meter follows the real output like `MasterMeterView`: level falls 24 dB/s, hold keeps the loudest peak, clip lamp, a click clears holds + lamp (`HeaderState::feed_master_meter` / `clear_master_meter`). (2) Per-effect meters: `Effect::take_gain_reduction_db` (Compressor), engine measures IN / OUT peak and gain reduction per insert (`Renderer::drain_fx_peaks`, no allocation), `LiveEngine` publishes them into 512 atomic slots keyed by (track id, GUI insert index), `TransportHandle::take_fx_peaks`, `StudioApp::set_fx_peaks`, `FxMeterState`; the Plugins tab editor draws IN / OUT bars and the compressor's gain-reduction bar and readout. 456 tests.
* CP08ap: three items. (1) Deleting a track removes the compressor sidechains that listen to it (status text from `MockProject::removeTrack`, Undo restores); loading a project drops sidechains whose source is missing or the track itself (`ProjectDocument`). (2) Per-track live meters: `Renderer::drain_peaks` measures each strip after its fader (no allocation), `LiveEngine` publishes them into a fixed table of atomics (`Shared::track_peaks`, 256 slots, cleared when the renderer has fewer tracks), `TransportHandle::take_track_peaks`, `StudioApp::set_track_peaks`, shared ballistics `MeterState::feed` (Master uses the same code on the real output); mixer strips show them. (3) Pattern clips are drawn like patterns (`paintClip`): pattern colour and name, one row per channel with steps, repeated to the clip's end, repeat marks, "(missing pattern)"; `draw_arrangement` takes the rack. 453 tests.
* CP08ao: Dashboard follows the theme like the original (colours from `DashboardView.cpp`; measured against the 5 captures: 4.1-189.6 -> 1.53-1.72); on-screen spelling "Yam Aar Studio/Tune/Beat Lab" restored; `theme_dump` example + `tools/compare_captures.py`; test `dashboard_colours_follow_every_theme_like_the_captures`. 448 tests.
* CP08an: user report (macOS): only the top edge could be dragged and header buttons were missing. (1) Cocoa swallowed presses on the left/right/bottom edge strip -> now forwarded to AppKit (`sizing::in_resize_border`, 4 pt). (2) `MIN_VIEWPORT` 1280x720 -> 1480x720 so the header's master meter / export / notes buttons are never dropped (below that the whole UI shrinks uniformly); `MIN_STUDIO_WINDOW` 1184x576. Golden references regenerated (layout below 1480 changed), real-window test adapted. 447 tests pass.
* CP08am: GUI verification, refinement and maintainability. (1) Docs/CI contradictions reconciled with real run evidence (CI 44076212057, Tests 44076216970); history kept. (2) macOS edge-drag redraw: runtime-created `YamAarWindowDelegate` (`windowDidResize:`), `Backend::events_live`/`LiveRedraw`, `StudioShell::live_redraw`, one-copy `present_owned`. (3) X11 live DPI via root `RESOURCE_MANAGER` PropertyNotify (verified on Xvfb by a second X client). (4) `WindowError::Context` (category/subsystem/platform/operation) and `yamaar_core::diag` + `YAMAAR_LOG` structured logging (never in real-time code). (5) Tests: `page_matrix` (3), `golden` (1 test / 6 references), `window_resize` +2, window unit +4, core diag +3 -> workspace 446 passed. (6) `resize_perf` example (timings). (7) Docs: PROJECT_STRUCTURE, MODULE_DEPENDENCY_MAP, APPLICATION_FLOW, GUI_RENDERING_FLOW, PLATFORM_BACKENDS, DEBUGGING_GUIDE, ERROR_HANDLING added; CROSS_PLATFORM_GUI_AUDIT, PLATFORM_TESTING, TEST_REPORT, KNOWN_LIMITATIONS, ARCHITECTURE, CI updated. Source behaviour of Studio/Beat Lab unchanged (28 oracle tests pass).

* CP08al: shared responsive GUI. `yamaar-ui::viewport::UiLayout` (logical layout / physical drawing / display scale, integer logical size, shrink only below 1280 x 720); Studio layout follows the window (viewport functions replace ~45 fixed 1480 x 900 constants; lower zone, tab strip, scroll bars, clip bar, footer adapt; responsive header right group; centred Dashboard); `Window::set_fullscreen` on X11 (`_NET_WM_STATE`), Win32 (borderless on the current monitor) and Cocoa (`toggleFullScreen:`), F11; Win32 `AdjustWindowRectExForDpi` min size and `GetDpiForWindow` after creation; no aspect lock. 432 tests; native CI green on Linux, Windows, macOS ARM (build + tests), macOS Intel (cross build). See docs/archive/CROSS_PLATFORM_GUI_AUDIT.md. Real Windows / macOS windows not observed.

* CP08ak: macOS windowed scaling / resize fix. Root causes (from the code): (1) the Cocoa back-end only re-read the window size after an `NSEvent`, and the Studio shell idles for up to an hour, so size changes that arrive without a following input event (zoom / full-screen animation, restore from the Dock, display change) were never picked up; (2) the window opened at the design size (1480 points) regardless of the screen, so on a 1440-point laptop AppKit clipped it and the aspect no longer matched the fixed 1480 x 900 design; (3) no aspect lock, so manual resizing produced letterbox bars; (4) pointer y was flipped with a cached height (wrong while resizing) and used the override scale instead of the backing scale; (5) the layer stretched the last frame; (6) no full-screen behaviour; (7) the minimum size (740 x 450) shrank the text below readable size. Fix: event waits are capped at 50 ms, sizes are `round(points x backing)` read live, `Expose` on minimise / restore / full-screen / occlusion changes, `setContentAspectRatio`, full-screen-primary collection behaviour, `resizeAspect` layer gravity, live pointer geometry, window opens fitted to the usable screen (`yamaar-window::sizing`, pure and unit-tested), Studio minimum 960 x 584. New `WindowConfig.aspect` / `fit_to_screen` (honoured on macOS only; Windows / Linux unchanged). 420 tests. NOT verified on a real Mac window.

* CP08aj: GitHub Actions workflows (`.github/workflows/ci.yml`, `tests.yml`, `gui-runtime.yml`) + `docs/CI.md`: required compile-only gates (fmt, Clippy -D warnings, foreign type-check, release build + test compile on Linux x64 / Windows x64 / macOS ARM64 / macOS Intel cross-compiled, macOS minimum-version check), non-blocking per-OS tests, nightly GUI runtime (headless renders everywhere, Xvfb self-tests on Linux). YAML parsed and the Linux commands run locally; never run on GitHub at the time of CP08aj (history preserved; the first run and its fixes are recorded under the CI-first-run entry and in docs/CI.md); no source changed.

* CP08ai: `cargo fmt --all` applied (103 `.rs` files, formatting only, no Cargo.toml/docs/fixtures touched); `cargo fmt --all -- --check`, clippy `-D warnings` and 410 tests all pass afterwards. Pre-format backup: YamAarStudio-Rust-Checkpoint-08ah-PRE-FMT-BACKUP.zip.

* CP08ah: `cargo clippy --workspace --all-targets -- -D warnings` is clean (also for the Windows/macOS back-ends with `--features check-foreign-backends`). Fixed the 3 deny-level errors (`approx_constant` in yamaar-dsp tune) and every real warning (unused import / dead code / unreachable pattern / redundant binding / needless cast / doc-list indentation / `Default for FsSource` / `matches!` / `c""` literal); added `clippy.toml` (argument/type-complexity thresholds) and four documented style allows (index loops over DSP buffers, NaN-aware comparisons, identical colour branches, untyped dlsym `transmute`). `cargo fmt --check` is still NOT clean (1240 hunks); no behaviour change; 410 tests.

* CP08ag: three items. (1) Compressor sidechain: engine feeds the key track's signal (after its inserts, before its fader; plain audio/MIDI tracks only, loops refused with a warning, sources processed first) to the detector; the Plugins tab compressor has an "SC: ..." button with a source menu (None, Sidechain on/off, tracks, loop entries disabled), saved as `sidechain {track, enabled}` on the effect (same keys as the original file), undoable. (2) Beat Station Play button toggles the transport. (3) Live Master meter: real output peaks from the audio stream drive the Master strip meter (instant attack, 24 dB/s fall, peak hold, clip lamp); 410 tests.

* CP08af: Beat Station Place button: the selected pattern becomes a clip (`ArrClip.pattern`) on the selected audio track at the playhead (whole beat, 1 beat per 4 steps); one undo step; saved as a Pattern clip with `patternId` (existing pattern clips read back with their id); 404 tests.

* CP08ae: renamed everything called "yam" to "yamaar": crates (`yamaar-core`, `yamaar-gfx`, `yamaar-ui`, ... folders, package and `yamaar_*` module names), `YamAarError` / `YamAarResult`, and display names ("Yam Aar Tune" -> "YamAar Tune", "Yam Aar Studio" -> "YamAar Studio"); no behaviour change, 402 tests.

* CP08ad: sound + YamAar Tune. `yamaar-dsp::drums` (synthesised kick/snare/clap/hat), `yamaar-engine::rack` plans pattern clips into drum hits (velocity, volume, equal-power pan, channel routing, mute/solo) mixed in `render_chunk`; `yamaar-fxparams` (shared Tune parameter tables, presets, scale masks) keeps the GUI independent of yamaar-dsp; `yamaar-dsp::tune` pitch tracker + TD-PSOLA correction (key/scale, retune speed, humanize, flex, formant shift/preserve, tracking, mix, amount, naturalize, per-note bypass, low latency) as an engine effect with plug-in delay compensation and bypass that keeps latency; Plugins tab YamAar Tune editor (`tuneeditor.rs`: Preset menu, Reset, Low Latency, key/scale menus, Natural/Modern/Hard Tune, note keyboard, Retune Speed dial + Hard/Fast/Medium/Slow, seven knobs, Preserve, gains), Add Plugin menu entry enabled; 402 tests.

* CP08ac: Beat Station rack is live (`rack.rs` data + edit ops, `app/rack_ui.rs` input, `beatstation.rs` geometry/drawing, `yamaar-app/src/rack_io.rs` project read/write keeping unknown keys): pattern chips (select, prev/next, add, duplicate, rename, delete), 16/32/64 steps with sideways wheel scroll, step toggle + click-drag painting, velocity lane, channel select, volume/pan knobs (double click resets), M/S, routing menu, add channel menu (drums + synth), channel delete; one undo step per gesture; saved in the project `rack`; Beat Making template now has the 5-channel kit, patterns Beat 1 / Fill and a 4-bar pattern clip; 381 tests.

* CP08ab: Plugins tab: chain cards (power/bypass/up/down/remove, Add Plugin menu) and effect editor (`fxeditor.rs`): EQ response curve with four draggable band nodes + band buttons + Freq/Gain/Q/Output knobs, compressor transfer curve + knobs, reverb decay, delay echo pattern + Sync; knob drag/wheel/double-click reset, undoable, saved as effect params and audible. Display maths in `yamaar-ui/src/fxmath.rs` (GUI crates stay independent of yamaar-dsp; `yamaar-app/tests/fxmath_parity.rs` guards drift); 372 tests.

* CP08aa: Device tab is live (`device::draw_device_rows`, `studio::device_state`, `StudioApp::device_click`): rows of the selected track's inserts with power / bypass / up / down / remove / expand / Edit, section caption, "+ Add Effect" menu (EQ, Compressor, Reverb, Delay; Tune and Nebula Synth disabled), quick-open buttons, output line by parent folder; power state saved (`Effect.enabled`); 366 tests.

* CP08z: template effects: Beat Making Drum Bus compressor (-14 dB, 3:1), Music Production Reverb/Delay returns, Mixing and Mastering EQ + compressor on every audio track, Drum Bus compressor 2:1, Reverb return, Master EQ + compressor (-8 dB, 2:1); 364 tests.

* CP08y: inserts are now audible and manageable: new inserts get the effect's default parameters (`yamaar_dsp::params::default_params`; the engine already renders EQ/Compressor/Reverb/Delay chains), Mixer insert-slot right-click menu (Bypass/Enable, Remove, Move Up/Down), bypass saved in the project; YamAar Tune refused with a message; 363 tests.

* CP08x: built-in effects from the Browser become track inserts (double click / row menu "Add to selected track" / drop on a track row): `TrackView.inserts`, Mixer strip slots show the names (3 per strip), undoable, saved as model effects (`write_inserts`); 360 tests.

* CP08w: Demo / Project rows open from the Browser (`ProjectRequest::OpenDemo` / `OpenFile`, handled by the shell: engine reset, browser state kept, history cleared, errors in the status line); 358 tests.

* CP08v: Templates -> new project (`yamaar-app::templates`: 6 built-in layouts with tracks, parents, 4-bar MIDI clips, sends, tempo/signature; `ProjectRequest::NewFromTemplate` drained by the shell, history cleared), `.mid` drag-drop onto the arrangement; 356 tests.

* CP08u: MIDI file import from the Browser (double click / row menu "Add to project"): `yamaar-midi::read_smf` (SMF 0/1, running status, note-off recovery, SMPTE refusal, max 64 parts), one MIDI track per file track before the Master, bar-rounded clip at beat 0 with velocities (new `MidiNote.velocity`, saved to the project), one undo step; 353 tests.

* CP08o: clip bar Start/End/Length inline editing (`parse_time`), Beat Lab Pencil tool, track header context menu (Rename/Duplicate/Move/Colour/Delete + Beat Lab lane variant), popup sub menus, track ids + track sync to the project; 332 tests.

* CP08n: right-click context menus (clip / empty space, per `showContextMenu`), modal rename prompt, MIDI Reverse, Add audio/MIDI clip, Select all; `MenuItem` popup model; shell forwards Right click and Text; project sync creates new clips and saves names; 323 tests.

* CP08b: `yamaar-ui::lookandfeel` (all `YamAarLookAndFeel` drawing: rotary / linear sliders, toggle, scroll bar, pop-up menu, tooltip, menu bar, title bar + window buttons), gallery example `laf_gallery`, structure test `lookandfeel`.
* CP08a: the last 12 glyphs (AutoWrite, Preroll, Close, Up, Down, Left, Right, Power, Bypass, Menu, Dock, Restore): the icon family is complete at 73 glyphs (the earlier ~110 estimate was wrong: `IconFamily.cpp` has 73 drawn icons); `Glyph::ALL`, a glyph-sheet example and test `glyphs_all`.
* CP07z: `yamaar-ui::dashboard` (Dashboard Home page, empty project lists) with `controls::draw_text_button_sized`; text sizes fitted to the capture (the UI font renders ~12 % narrower than the JUCE sizes, e.g. hero 27, nav 12.9, hints 12.55); oracle test `dashboard` (< 2.0, measured 1.6).
* CP07y: Beat Lab mode of the Studio window (`beat_lab_state`): Mixer Insert strips (B button, no IN/OUT rows, disabled R, scroll bar) + cyan Master (`draw_mixer_scroll`), Beat Lab toolbar (`draw_toolbar_row_beat_lab`: Minimize/Expand, PAT|SONG, Pencil, editor bar shifted 32 px), compact track headers (no icon / R / knobs, larger name), no pinned Master row, "TRACK" corner, Beat Lab status text; plus the 5 px border-coloured splitter above the lower zone (also fixes Studio). Whole Beat Lab window 6.3 -> 4.3/255, Studio 2.4 -> 2.1; oracle test `beatlabmixer` (< 3.2, measured 2.5).
* CP07x: `yamaar-ui::device` (Device tab no-devices state: header, + Add Effect, output line, empty message, 4 quick-open buttons) via `open_page = 1`; source-derived, no capture to diff; smoke test `device`.
* CP07w: `yamaar-ui::audioeditor` (Audio Editor tab empty state: 34 px toolbar per `AudioEditorLayout` fold level 0, hint, scroll bar, inspector column with 6 tabs + Processing page) selected through `open_page = 4`; glyphs Cut, Copy, Paste, Fade, Marker, Info, Fit, Inspector, Spectrum (61 total); oracle test `audioeditor` (< 1.5/255, measured 0.9; toolbar 2.6, wave 0.4, inspector 1.9).
* CP07v: `yamaar-ui::beatstation` (Beat Station tab: pattern picker bar, 4 channel rows with knobs / M / S / route, 16-step grid, velocity lane) selected through `open_page = 5`; glyphs Plus, Duplicate (52 total); oracle test `beatstation` (< 2/255, measured 1.3; grid 0.3, lane 0.9, rows 5.7).
* CP07u: `yamaar-ui::pianoroll` (MIDI Editor tab: toolbar with tool buttons / grid combo / key chip / 8 chips / audition + follow, property row, ruler, 72 px keyboard, note grid with notes, Velocity lane with tabs + stems, scroll bars) selected through `open_page = 2`; 9 glyphs (Pencil, Eraser, Speaker, Chord, Ghost, Magnet, Quantize, Gain, Search; 50 total); oracle test `pianoroll` (< 3/255, measured 2.2: grid 0.7, lane 0.9, toolbar 5.1).
* CP07t: `yamaar-ui::plugins` (Plugins tab, empty-chain state: chain list, title, + Add Plugin, hint, effect card) selected through `StudioState::open_page = 3`; oracle test `plugins` (< 1.5/255, measured 0.8).
* CP07s: lower-zone right controls (`editorbar::draw_zone_controls`: Full and Detach flat icon buttons, Hide / Show panel toggle) + glyphs Full, Detach (41 glyphs); oracle test `zonecontrols` (< 3/255, measured 1.5). Whole window 2.4.
* CP07r: sidebar Preview Player card (caption, info, progress, Play / Stop, volume slider) + collapse chevron in `yamaar-ui::sidebar`, composed into the Studio window; oracle test `previewplayer` (< 6/255, measured 4.6). Whole window 2.4.
* CP07q: `yamaar-ui::mixer` (86 px channel strips: colour bar, name, 3 insert slots, + Sends, IN/OUT selectors, pan ring + L/R scale, R/M/S, fader with 0 dB tick, segmented stereo meter with clip lamp, dB label; 104 px Master strip + separator) composed under the tab strip via `studio::mixer_strips`; oracle test `mixer` (< 2.2/255, measured 1.5; was 15.6). Whole window 6.2 -> 2.7.
* CP07p: `yamaar-ui::navbar` (16 px nav bars, thumb, grips, - / + zoom buttons) composed into the Studio window; arrangement bottom corrected to 535 (Master lane at 479); region diffs: vertical bar 1.6, horizontal bar 0.1.
* CP07o: `yamaar-ui::studio` (full Studio composition + demo state + footer), track-type icons in track headers, glyphs Audio/Midi/Folder/Master, track name inset fix; oracle test `studio` (per-region limits), evidence cp07o-studio-rust-1480x900.png.
* CP07n: `yamaar-ui::toolbar::draw_toolbar_row`; glyphs AddAudio, AddMidi, Minimize, Pointer, Lasso, Range, Stretch, Knife, Trash, Reverse, Automation (+ Destructive category); oracle test `toolbar` (< 3.5/255, measured 3.0).
* CP07m: `yamaar-ui::clipbar` + `controls::draw_combo` / `draw_property_field`; oracle test `clipbar` (< 4.5/255, measured 3.9).
* CP07l: `yamaar-ui::arrangement` (rows, grid, folder summaries, clips, waveform envelope `wave_amp`, playhead); oracle test `arrangement` (< 5.5/255, measured 3.9).
* CP07k: `yamaar-ui::controls` (MiniKnob, text button, menu dots) and `yamaar-ui::tracklist::draw_track_header`; oracle test `tracklist` (< 3/255, measured 1.6 excluding the not-yet-ported track icon).
* CP07j: `yamaar-ui::timeline::draw_ruler` (24 px ruler, JUCE tick/label rules, loop range, clipped playhead), oracle test `ruler` (< 1.5/255, measured 0.7).
* CP07i: lower-zone boxed tab strip (`editorbar::draw_tab_bar`, six tabs, raised surface + hue label), oracle test `tabbar` (< 6/255, measured 4.0).
* CP07h: `yamaar-ui::editorbar` — tinted editor-bar buttons (on = lit surface, off = 12 % wash + 50 % outline), oracle test `editorbar` (< 9/255).
* CP07g: `yamaar-ui::sidebar` — icon rail (8 plates), Browser page frame, search field, 12 category rows; 9 more glyphs (Home, Instruments, Effects, Samples, AddFolder, Expand, NewFile, Projects, Settings); oracle test `sidebar` (mean diff < 4.5/255).
* Added `ui-spec/original-bounds.txt` (measured from the original's own renders) and the oracle loader/tests.
* yamaar-gfx: `Color::{argb, brighter, darker, interpolated_with, hsb, from_hsv, perceived_brightness, with_alpha_f}` with the original's truncation/lane arithmetic; `LinearGradient` fills/strokes for rounded rects and discs.
* yamaar-ui: `palette` module — the original's 5 presets, derivations, high contrast, custom colours, semantic hues, track colours, sizes.
* yamaar-ui `material` (raised plate, surface, solid lit glyph, tones, depth steps) and yamaar-gfx `fill_path_linear` / `stroke_path_linear` / `Path::bounds`.
* yamaar-ui `glyphs`: Glyph family (7 glyphs), category hues, contrast fitting, `draw_icon_button`; pixel oracle `ui-spec/oracle-transport-graphite-1480x900.rgb`.
* yamaar-gfx `sfnt` (CFF/glyf/cmap reader) and `sysfont` (system sans, original metrics); yamaar-ui `lcd` (header LCD display).
* yamaar-ui `header` (draw_header), 7 more glyphs (undo, redo, loop, metronome, follow, render, notes) with thick-stroke outlines; header pixel oracle; hint bar, mode switch, master meter, auto-read glyph (header complete at 1480 px).
* No existing public API changed; protected crates untouched.

## 0.0.5 — Checkpoint 05
yamaar-audio-io: stream/backend traits, lock-free transport, LiveEngine (audio callback), live MIDI notes, pump stream, ALSA back-end (dlopen), winmm and AudioQueue back-ends (unverified), `yamaar` CLI; Renderer::new_shared + reset_effects; 25 new tests (170 total). Docs: PLATFORM_TESTING.md, archive/AUDIO_BACKEND_INVESTIGATION.md.

## 0.0.6 — Checkpoint 06 (GUI foundation)
New: yamaar-gfx (software renderer), yamaar-ui (theme, layout, 14 widget types, popups/tooltips, docking model), yamaar-window (X11 tested; Win32/Cocoa unverified), yamaar-gui-tests (79 tests), `yamaar-gui` demo binary (window, `--screenshot`, `--selftest`). Changed: root Cargo.toml, yamaar-app Cargo.toml/lib.rs. Nothing else in the existing crates changed (hash-verified). 249 tests total.

## 0.0.4 — Checkpoint 04
Added yamaar-engine::legacy_synth and MIDI-track rendering (notes → built-in sound → insert chain → fader/pan → sends); 11 new tests (145 total). MIDI clips with controllers and tracks with Nebula Synth now warn instead of being skipped silently.

## 0.0.3 — Checkpoint 03
Added yamaar-engine::automation (curves, parameter mapping, 32-frame-grid gains) and its use for track volume/pan, send level and built-in effect parameters; 12 new tests (134 total).

## 0.0.2 — Checkpoint 02
Added yamaar-dsp::resample (cubic, HQ sinc, fade_shape), yamaar-engine::clip_edit (segments/reverse/gain/fades from `audioEdit`), render-time sample-rate conversion; 13 new tests (122 total). Rate-mismatch clips are no longer skipped.

## 0.0.1 — Checkpoint 01
Initial workspace, model, project I/O, DSP (EQ/comp/reverb/delay), offline mixer render, WAV/AIFF, 109 tests, docs.

## 08c
- Added StudioShell (native window host for StudioApp), `--studio-screenshot`, `--studio-selftest`, default Studio window; tests for StudioApp hit-testing.

## 08d
- Vertical wheel scrolling of track rows (header + arrangement), clamped, thumb position derived; test added.

## 08e
- Nav thumb drag, h-zoom buttons, horizontal wheel, track-click scroll fix; test added.

## 08f
- Transport buttons + playback clock + position/time read-outs; test added.

## 08g
- Keyboard input path, BPM LCD editing, Space = play/pause; test added.

## 08h
- Project loading into the Studio UI, audio engine bridge, transport requests, sample project, CLI flags, tests.

## 08i
- Renderer hot-swap in the live engine; UI track edits written to the project and applied live; tests.

## 08j
- Mixer fader/pan/R/M/S input, undo/redo, save to disk, tests.

## 08k
- Clip select/move/delete with undo, written to project + engine; tests.

## 08l
- Clip resize, split (S), duplicate (Ctrl+D), project/engine sync, tests.

## 08m
- Snap/Insert dropdowns, tool behaviours (Knife, Lasso, Range, Marquee, Stretch preview), two-edge resize, Shift toggle, MouseDown modifiers, clip-bar texts; tests.

## 08p
- Minimize/Collapse compact rows, header edge resize, icon picker, automation lanes (UI only), Beat Lab lane drag reorder, double-click; project sync of minimized/collapsed/height; 338 tests.

## 08q
- Automation points saved to / loaded from the project and played by the engine curves; 339 tests.

## 08r
- Browser accordion with real Desktop listing, search, in-place folders, drag/drop and double-click audio import (asset + clip, engine reload); 343 tests.

## 08s
- Browser Settings (sample folders saved), Samples / Packs / Files lists, Preview Player (second stream); 346 tests.

## 08t
- Favorites with stars (saved), Favorites category, Browser row right-click menu, Templates list; 348 tests.

## CP09l-1 — hosted instrument MIDI-track workflow
- A VST3 instrument can only be added to a MIDI track, once, and sits at slot 0 (effect lanes shift with their effects); it cannot be moved behind effects.
- Live keyboard goes to the hosted instrument of the first armed/monitored MIDI track listening to "all".
- Device tab labels the instrument. UNIT TESTED + HEADLESS TEST VERIFIED (Synth fixture). REAL PLUGIN: NOT VERIFIED.

## CP09l-2/3 — program change and plug-in MIDI output
- Program change (live device 0xC0, engine event, VST3 program-change parameter); fixture Synth gained parameter 303.
- Hosted instrument notes reach the track's MIDI output (in-process only). See `archive/INSTRUMENT_MIDI_TRACEABILITY.md`.

## CP09m — PDC for live input, keyboard and sidechain
- Sidechain keys are aligned with the listener's input (`align_sidechains`); live-path strips drop route-balancing delays; `live_latency_frames`. See `archive/PDC_LIVE_TRACEABILITY.md`.

## CP09n — real-time soak
- `rt_soak.rs` and `docs/REALTIME_MEASUREMENTS.md`.

## CP09o — the two release-mode test failures explained and fixed (tests only, no product change)
- `engine_plays_and_stops`: ALSA's `null` device does not pace itself, so an optimised build plays the whole sample song within a few polls; the test now polls every ms and takes the playhead's advance as the evidence.
- `recording_undo_shell`: the scripted output only advances when the test pulls it, so the second recording started while the engine still had a pending Stop that moved the shown playhead (the take then began at beat 9, and in release was empty). The test now waits for the transport to stop first.
- `cargo test --release --workspace`: 1271 passed / 0 failed (was 2 failures); debug: 1271 / 0.

## CP09p — big state, Device-tab plug-in list, final report
- State >1 MiB moves in chunks (remote_big_state.rs); Device "+ Add Effect" lists installed plug-ins; Edit opens the plug-in editor; docs/archive/FINAL_REPORT_PLUGIN_SYSTEM.md.

## Audio Editor full pass (2026-11-23)
- yamaar-dsp: `spectrogram` (port of `Spectrogram.cpp` + the editor's image mapping). yamaar-engine: `edit_clip_audio`. yamaar-ui: `AudioEdit` mirrors every `audioEdit` field with the warp maths; `audiowave` (ruler, bars, hover time, beat grid, fades, markers, spectral), `audiopages` (inspector pages), host request queue (`AudioRequest`/`AudioHostResult`). yamaar-app: `studio_shell/audio_ed.rs` (decode, Normalize, Detect, Play/Loop, Spectrum).

## roadmap final (campaign pass)
- ProjectManager: whole-project undo steps now store a clip-level `Delta` (undo and redo) instead of full pre/post copies; `Project::clone_without_clips`.
- Added `yamaar-tests/examples/bench.rs` (reproducible benchmarks) and `docs/PERFORMANCE_BENCHMARKS_roadmap.md`.
- Verified: fmt --check, clippy -D warnings, cargo test --workspace (2018 passed, 0 failed, 1 ignored). Ownership flip (GUI -> ProjectManager) is NOT done; see ADR-0007.
- Ownership flip (ADR-0007): `ProjectManager` owns the open project and its Undo/Redo; shell project copy and `removed_*` stashes removed; Studio is a view (`ProjectBridge`); typed `Batch`, `DeleteClip` (with asset restore), `DeleteInsert`, `LinkedCopy`, `MakeUnique` used by the GUI; `ProjectManager::{edit, mirror, record_step, replace, clear_history, last_command}`; redo returns exactly what undo removed.
- Unassigned area: clips whose audio file is missing are listed as missing and kept (`UnassignedMeta.missing`); fixed a `usize` overflow when listing an Unassigned clip with no lane. New docs: MACBOOK_/WINDOWS_BUILD_TEST_INSTRUCTIONS, MIGRATION_VERIFICATION, LINUX_VALIDATION_REPORT, SECURITY_UNSAFE_AUDIT, PERFORMANCE_BENCHMARKS.
- Typed commands (campaign pass 2): `SetArm`; `DeleteTrack`, `DeleteTrackAndClips`, `AddTrack`, `SetClips` in the ProjectManager (validated, atomic, exact undo); Studio fader/pan/Mute/Solo/Arm, track delete, and Sends add/remove now go through them; clip-only and add-track gestures are recorded as `SetClips` / `AddTrack`.
- Robustness: save and render-finish paths no longer `expect()` (a closed project or a vanished track gives a message instead of a panic); new `corrupt_input.rs` feeds truncated and bit-flipped copies of the small codec fixtures to the ogg/mp3/aac/m4a/aif/au/caf decoders (no panic).

## v22 (unreleased)
- Format v22: typed Channel Rack (Channel/Pattern/Step/Note entities), migration + `.v21.bak` backup rule, typed rack commands wired to the Beat Station UI.
- Typed effect, automation and side-chain commands (loop-safe `would_cycle`); every effect GUI action, every automation lane edit and the side-chain menu now use them. New menu entry "Delete track and its clips". See ADR-0008.
