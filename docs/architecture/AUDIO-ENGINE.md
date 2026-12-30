# Audio engine

**Crates:** `yamaar-engine` (rendering), `yamaar-audio-io` (devices, the audio callback, transport), `yamaar-dsp` (effects), `yamaar-media` (file formats), `yamaar-midi`, `yamaar-midi-io` · **Decision:** ADR-0011 (stream recovery).

## Responsibilities

| Concern | Crate / file | Key symbols |
|---|---|---|
| Mix a project into audio (offline and live) | `yamaar-engine/src/offline.rs` (+ `offline/build.rs`, `live.rs`, `streams.rs`, `taps.rs`, `cache.rs`, `hosting.rs`) | `Renderer`, `RenderSettings`, `RenderResult`, `render_project`, `render_project_with` |
| Audio callback, transport, renderer swap | `yamaar-audio-io/src/live.rs`, `transport.rs`, `session.rs` | `LiveEngine::process`, `LiveControl`, `RendererSwap`, `LiveSession`, `TransportHandle`, `TransportState`, transport `Command` (`Play`, `Pause`, `Stop`, `Seek`, `LoopStart`, `LoopEnd`, `LoopEnabled`, `FreeRun`) |
| Devices and streams | `yamaar-audio-io/src/device.rs`, `devices.rs`, `labels.rs`, `linux.rs`, `windows.rs`, `coreaudio.rs`, `pump.rs`, `capture.rs`, `relay.rs`, `watchdog.rs` ([AUDIO-DEVICES.md](AUDIO-DEVICES.md)) | traits `AudioBackend`, `OutputStream`, `InputStream`, `AudioCallback`; `devices::Manager`; `PumpStream`; `CaptureStream` |
| Built-in effects and analysis | `yamaar-dsp/src` | `eq.rs` (4-band RBJ), `compressor.rs`, `reverb.rs` (Freeverb topology), `delay.rs`, `drums.rs`, `tune.rs`, `loudness.rs`, `resample.rs`, `spectrum.rs`, `spectrogram.rs`, `params.rs` |
| Plug-in effects/instruments in the mixer | `yamaar-engine/src/hosted.rs`; `yamaar-plugin-engine` | traits `HostedFx`, `PluginProvider` |
| Tempo changes | `yamaar-model/src/tempo.rs` | `Clock` (beats and time); `Clock::flatten` gives the renderer a copy of the song at one constant tempo, so nothing else in the engine knows of changes (ADR-0026) |
| Live playing of a Beat Station channel | `yamaar-engine/src/offline/live_voice.rs` | `RenderSettings::live_channel`, `LiveVoice` (ADR-0024) |
| Automation | `yamaar-engine/src/automation.rs`, `param_lane.rs` | `Curve`, `Node`, `Shape`, `Param`; `MixValues` for live parameter changes |
| Delay compensation | `yamaar-engine/src/pdc.rs` | `PdcPlan`, `DelayLine` |
| Channel Rack playback | `yamaar-engine/src/rack.rs` | `RackPlan` |
| Disk streaming of long audio | `yamaar-engine/src/disk_stream.rs` | `StreamingSources`, `StreamProducer`, `StreamConsumer` |
| Export and stems | `yamaar-engine/src/export.rs`, `export/lossy.rs` | `FileFormat` (`Wav`, `Aiff`, `Flac`, `Mp3`, `Ogg`, `Caf`, `Au`), `ExportSettings`, `StemSettings`. WAV, AIFF, FLAC, CAF and AU are written by `yamaar-media` (`wav`, `aiff`, `flac`, `caf::write`, `au::write`); **MP3 and Ogg Vorbis are produced by the user's own `ffmpeg`** (found through `YAMAAR_FFMPEG` or `PATH`); without it the export fails with a message saying what to install. No encoder library is linked. `FileFormat::ALL` lists all seven formats |
| Recording | `yamaar-engine/src/recorder/`, `midi_recorder.rs`, `monitor.rs` | `recorder::session`, `ring`, `writer`, `placement` |
| Freeze / bounce | `yamaar-engine/src/track_render.rs` | derived project rendered by the ordinary offline renderer |

## The real-time contract

`LiveEngine::process` (the body of the audio callback) must:

* **not allocate**, **not take a blocking lock** (the renderer and parameter-lane hand-off use `try_lock` only), **not do file I/O**, and **not log** (`yamaar_core::diag` formats strings and locks stderr; its own header forbids real-time use);
* receive control through lock-free rings and atomics (`transport.rs`: commands travel through a fixed ring of atomics; the producer side is serialised by a mutex that only control threads take);
* publish state through atomics (meters, track peaks, FX peaks, spectra);
* clamp output to ±1 and make it finite; Play/Pause/Stop/Seek use 5 ms gain fades; Stop returns to the render start and resets effect state; the engine stops by itself at project end plus tail.
* A hosted plug-in is one running thing that the old and the new renderer share. While one fades into the other, the two are played side by side and each shared plug-in is run once, with its input and side-chain key faded (`render_live_fading`). An instrument that holds notes of the player (a key, the sustain pedal) is not reset, and a loop or jump ends only the clips' notes.
* A built-in effect that stays on its track (same effect, kind and bypass) moves to the new renderer with its state and counts as shared, like a plug-in (`mark_shared`, `carry_state`). The contents of the compensation delay lines and the voices of the built-in synth are copied over when the lengths and notes still match.
* Where a built-in effect cannot be shared (its order changed, which track feeds which changed, or a delay or reverb was switched off or on), the new renderer gets effects of its own that take over the running state (`yamaar-engine/src/offline/fork.rs`, `Effect::fork_begin` / `fork_step` / `fork_finish`). The state is copied in parts, at most 256 frames of effect memory per audio frame (2048 at least per callback), while the old renderer goes on playing; then the two are played side by side and crossfaded over 5 ms (raised cosine shape). Only the tracks whose chain changed copy, unless the routing makes that impossible. The new order is heard later by the time the copying takes, which grows with the delay memory in use. Edits that arrive meanwhile wait, and the newest is taken next.
* **Hosted plug-ins** are one running instance each. Where an edit leaves their order alone, or removes, replaces or bypasses one, nothing of them is copied: the instances go on and `take_hosted` (`yamaar-engine/src/offline/retire.rs`) fades what they are given. A step such an edit can make is taken out over 1 to 3 ms (`Smooth`, `yamaar-audio-io/src/splice.rs`).
* **A new order of hosted effects while the song plays** is made with second instances (below). The **linear prediction** (Burg, order 128, `splice.rs`) serves only a renderer of another project or sample rate that cannot be played beside the old one.

### A new order: second instances, warmed beside the running ones

A plug-in's output depends on everything it has heard, and one instance can hear one input. So one instance of each cannot give both orders, and no plug-in interface offers its memory for copying.

1. The application sees that hosted effects changed places (`reordered_plugins`, `project_view/engine.rs`) and, while the song plays, asks the registry for new instances of them (`PluginRegistry::renew`). Each is made from the running one's saved settings, as when a project is loaded. The running ones stay with the old renderer. Instruments are never doubled. A setting changed meanwhile goes to both.
2. The engine sees other instances in other places (`Renderer::mark_warm`) and runs the new renderer beside the old one, unheard. The old order is what is heard, unchanged. Plug-ins that both drive (the instrument, ones further down) run once and are given the old signal. So do the built-in effects in front of everything that changed (same effect, same settings, no latency, side-chain or automation, not bypassed): their input is the same in both, so they run once, what they hold is exact, and nothing of them has to warm. Fader, pan, mute, send and built-in knob changes apply to both renderers.
3. A 20 ms crossfade goes to the new renderer. What was ringing or removed moves over with it, and the old instances are released by the control thread.

#### How long the warm-up is

The new renderer is ready when what runs on its own has heard as much of the signal as it remembers.

* **What an effect remembers is measured** (`yamaar-engine/src/probe.rs`), not taken from a reported tail. Two instances with the same settings are used: one hears 1.3 s of loud noise and a low tone first, then both get the same quiet signal. From the point on where their outputs stay within -60 dB of each other (for 4.5 s of audio), the past no longer matters. The answer is a number of frames, *longer than 10 s* (still shrinking), or *cannot be rebuilt* (they do not come to agree and do not get closer: an oscillator of their own, random numbers, grains placed by the whole past). Built-in effects of a changed chain are measured when the renderer is built (`Renderer::probe_memory`); hosted plug-ins with two more offline instances, each in a worker (`yamaar-plugin-engine/src/probe.rs`). One thread per registry measures, one plug-in at a time. Answers are kept by effect, settings, sample rate and tempo.
* **The engine asks every block** (`Renderer::warm_need`): the memories of a chain added up, the longest changed chain, plus 0.1 s and what is on its way through the delays. So the change-over comes as soon as that much has been run, which for effects without memory is about 0.1 s.
* **Without an answer the fixed time applies**: 4 s, or the longest reported tail up to 10 s, plus what is in the pipelines. That is so while a measurement is still running, where it failed (an instance that could not be made or that stopped working), where plug-ins run in the program's own process (nothing is measured there), where something cannot be rebuilt, and after a setting of a new instance or of a measured built-in effect is changed during the warm-up (what was measured was measured with the old value).
* The wait never exceeds 10 s plus the pipelines, except for a new instance that stopped working, below.

A measurement is a measurement with one kind of signal. A memory that only other material fills (a gate that the burst does not open, a learned profile) is not seen, and *cannot be rebuilt* means that the new order may sound different, which the status line says.

Another edit during the warm-up puts the old renderer back in place and starts again against it. The same second instances keep the time they have run; the built-in effects that warmed move to the newer renderer where its chain is the same, and where it is not the time starts over. Stop, Pause, a seek and a loop jump end the warm-up at once. If a second instance cannot be made (module gone or changed, settings unreadable), the running instance takes its new place as before and the user is told that the change may be heard. If a second instance **stops working while it warms**, it does not take over: the engine holds the old chain, the registry makes the running instance the project's again and asks for a rebuild, and the status says that the change may have been heard. Without that rebuild the engine gives up after twice the longest wait and treats it as any stopped plug-in. A value set in a plug-in's own window, like one set in the program, goes to the running instance too.

What this gives, measured with stand-ins (KNOWN-LIMITATIONS.md has what it does not give): until the change-over the output is the old order to the sample; after it, it is within 2e-7 of the new order having always been, for plug-ins whose state is a function of the last few seconds of input and of their saved settings.

### What is known about a reorder (`yamaar-model/src/reorder.rs`)

`judge_move` sorts the move of one effect of a chain into: unchanged, crossfaded (built-in effects only; their state is copied), prepared (hosted plug-ins: second instances, heard once they are ready), tail may change (a reported tail longer than 10 s), unknown (a plug-in that is not loaded), unsupported (an instrument). The traits come from the loaded instances (`PluginRegistry::traits`); no engine or UI code knows plug-in names.

The application asks before a move from the strip's menu while the song plays, for prepared, tail may change and unknown (`yamaar-ui/src/app/reorder_ui.rs`). The status line counts the preparation down and says the new order plays once the engine confirms it. Undo, redo, dragging and moves while stopped are not asked about; undo, redo and dragging while playing are prepared the same way.

### When a change-over is over

`RendererSwap::submit` numbers each renderer. The callback publishes the number (`TransportHandle::settled_generation`) once that renderer is in, its fade is done and as many frames have passed as the plug-ins' latencies add up to, so that nothing made before it is still on its way. It counts frames, not worker replies: a worker's answers come in order (one counter), and a worker that has died passes its input through.

### Hosted plug-ins that are added, removed, replaced or bypassed

A bypassed plug-in is not part of the chain that is built, so bypass, removal and replacement are the same to the engine. The slot **moves** (it is not copied) into the new renderer as a *retiring* unit at the place it had in the chain, at most 16 ringing per track (with one more, the one that has rung longest is faded out over 100 ms):

* an effect that says it keeps a tail (`HostedFx::keeps_tail`, which every real plug-in does) has its **input** faded out over 10 ms while the signal past it is faded in, `out = dry × (1 - g) + plugin(input × g)`; one that says it has none is faded at its output;
* an instrument is sent "all notes off", note-off for every note, pedal-up (CC 64, CC 66) for every pedal and a centred pitch wheel on every channel where they were moved (no "all sound off", which would cut the release), and its release is added to the track;
* it is run until its output has stayed below 1e-5 for 4.5 s (`DELAY_MAX_SECONDS` + 0.5 s), or for 60 s at most, the last 100 ms of which fade it out (a plug-in cannot say whether its sound will ever end). Sound that neither falls nor pauses for two seconds is taken to be the plug-in's own (noise, a drone) and faded out then;
* a stop or a seek ends it at once, as it ends the built-in tails;
* a plug-in whose tail is over or closed, or that could not come along (its track was removed, no room), is cleared, so that an undo does not play what it still held (`HostedFx::clear_when_idle`). For a worker this only marks what the worker is to do. For a plug-in in this process clearing is a call into the plug-in: the callback only notes it, passes the plug-in through, and the control thread does it (`service`, or `revive` for an undo). A stop or a seek still resets on the callback.

An added or switched-on effect has its output faded in over 10 ms. The instance belongs to `PluginRegistry`: one that left the project stays on a retiring list (at most 64, at most 90 s: backstops above what the engine itself allows) until no renderer holds it or its tail is over, and is closed on the control thread (`service`, or the next build). Put back while it is still held, it is the same instance (`revive`). Nothing of this allocates, frees or takes a blocking lock in the callback; a plug-in that is busy with control work passes the block through, as before.

Compensation delay lines are handed over by swapping buffers. Where a delay's length changed (a plug-in with latency came or went), the newest samples are copied into the new line (at most 262,144 frames, `MAX_PDC_FRAMES`).

### Tails of bypassed and removed delays and reverbs

A delay or reverb that is bypassed, switched off or removed stays in the signal path as a *trail* (`offline/trails.rs`): it hears silence, and what it holds is added to the signal until it has been under -100 dBFS for the longest delay time plus 0.5 s. Switched on or put back, it is the same effect again. Removed ones are remembered by the application (`Trails`), at most 8. A trail that never held anything does nothing, so a freshly opened project and an export are unchanged.

### What an edit keeps

| Edit | Built-in effect | Hosted plug-in |
|---|---|---|
| Order changed on a track | state and tail kept (copied) | same instance, state and tail kept; the sound changes at one instant |
| A neighbour added, removed, bypassed or replaced | state and tail kept | same instance, state kept |
| Its own settings changed (delay time, feedback ...) | state kept; settings glide or switch | same instance |
| Delay or reverb bypassed, switched off, on again | tail rings out; same state when on again | rings out as a retiring unit; the same instance if switched on while that lasts |
| Other effect bypassed, switched off, on again | starts afresh (no audible tail of its own) | as above |
| Delay or reverb removed | tail rings out; state kept if put back | as above (every plug-in, whatever it is) |
| Delay or reverb replaced by another effect | the old one's tail rings out | as above; the old tail runs through the new effect if they share the place |
| Plug-in latency changed (it came, went or was bypassed) | the track is as late as the chain now is, at once | |
| Moved to another track | the project model has no such command: it is a remove and an add | same |
| Sample rate or project changed, new audio stream | starts afresh | prepared again |

### Debug builds

The crates the callback runs in (`yamaar-core`, `-dsp`, `-engine`, `-audio-io`) are built with `opt-level = 3` in the dev profile too. A debug build has the same audio deadline; unoptimised, the engine was measured to take about six times longer and to miss deadlines even without edits. Only the optimisation level is overridden: debug assertions and integer overflow checks stay on. As a check that this hides no error, the tests of these four crates and `yamaar-tests` were also run with `opt-level = 0` for them in the campaign that introduced the setting (701 passed, 0 failed, 1 ignored; not repeated since). The cost: a debugger sees optimised code in these crates; to step through it, set the level back locally.

### Spectrum analysers

The equalisers' analysers start at different fill positions, so that many of them do not all run their 1024-point FFT in the same callback.
* Keys, the sustain and sostenuto pedals and the pitch wheel of the player are recorded per hosted instrument (`Given`, `Controls`) and brought in line with what the player holds at every block. A stop, seek or loop ends the clips' notes; where the player's pedal holds some of them, it is lifted and pressed again. An instrument that was let go of while stopped is still rendered for 10 s (`ring_out`), so that its release is heard. A renderer that is built around a plug-in that has run before, and does not take over from the renderer that ran it (a new audio stream), first ends all its notes and sets the pedals and wheels of all channels (`HostedFx::ran_before`).

New renderers are built **off** the audio thread and swapped in (`RendererSwap`, `swap.submit`); parameter-only edits skip the rebuild (`MixValues`). Plug-in processing in a separate process uses a shared-memory ring and never waits on the worker (see [PLUGIN-HOST.md](PLUGIN-HOST.md)).

Enforced by tests: `crates/yamaar-tests/tests/realtime_safety.rs` and `rt_lock_audit.rs` (counting allocator / source audit of the callback path), `crates/yamaar-gui-tests/tests/alloc_free_render.rs`, `crates/yamaar-plugin-engine/tests/rt_safety.rs`, `rt_soak.rs`, `remote_rt.rs`, and the benchmark `crates/yamaar-plugin-engine/tests/callback_bench.rs` (see [../development/PERFORMANCE.md](../development/PERFORMANCE.md)).

Real-time priority: `yamaar-audio-io/src/rt_priority.rs` requests it for the audio thread and reports the result (`RtStatus`); `YAMAAR_RT_PRIORITY=0` turns it off. A refused request is printed to stderr even without `YAMAAR_LOG`.

## Back-end status

| Back-end | File | Status |
|---|---|---|
| Software/test back-end (pump thread) | `pump.rs`, `devices/tests.rs` | IMPLEMENTED, tested on Linux |
| Linux ALSA (`libasound.so.2` through `dlopen`) | `alsa.rs` | IMPLEMENTED; tested against ALSA's `null` device; **no real sound hardware tested** |
| Linux PulseAudio / PipeWire, JACK (loaded at run time) | `pulse.rs`, `jack.rs`, joined by `linux.rs` | IMPLEMENTED; tested against real servers with virtual devices; **no real sound hardware tested** |
| Windows WASAPI (shared mode), WinMM as fallback, devices through the MMDevice API | `wasapi.rs`, `winmm.rs`, `windows.rs`, `mmdevice.rs` | WRITTEN; run **under Wine only**, never on Windows |
| macOS AudioQueue, devices through CoreAudio | `coreaudio.rs`, `mac_devices.rs`, `handoff.rs` | WRITTEN; **type-checked only**. `handoff.rs` is a lock-free SPSC ring (`Handoff`) |
| ASIO, WASAPI exclusive mode | none | NOT IMPLEMENTED |

MIDI: `yamaar-midi-io` has `alsa_rawmidi.rs` (Linux), `winmm_midi.rs`, `coremidi.rs` and a scripted test double (`scripted.rs`, never used by the application). Same status: Linux with no hardware tested; Windows linked but never with a device; macOS type-checked only.

## Stream failure and recovery

Policy is ADR-0011 (a lost device does not silently switch; the shell reports `EngineBridge::take_error`; recording device loss is covered by `recording_device_loss_shell.rs`, `audio_device_transitions.rs` and `recording_real_server.rs` in `crates/yamaar-gui-tests/tests/`). A WASAPI output whose device was only reset goes on without a new engine ([AUDIO-DEVICES.md](AUDIO-DEVICES.md), *Reset, sleep and a changed format*). Device list/hot-plug logic: `yamaar-audio-io/src/devices.rs` and `yamaar-midi-io/src/devices.rs`.

## Deterministic offline render

`Renderer` renders in `yamaar_core::limits::CHUNK_FRAMES` = 1024-frame chunks; the same code path serves export, freeze and the live engine, which is why `crates/yamaar-tests/tests/manager_snapshot_parity.rs` and the render characterization tests can compare them. DSP effects are compared sample by sample with reference data (`crates/yamaar-dsp/tests/effects_reference.rs`).

## Known limitations

No real audio device was tested, and there is no ASIO back-end and no exclusive mode on Windows. See [../status/KNOWN-LIMITATIONS.md](../status/KNOWN-LIMITATIONS.md).

## Debugging

| Problem | Start here |
|---|---|
| no sound / glitches | `yamaar devices`, `yamaar tone --seconds 3 [--device ID]` (prints `xruns`); never add logging in the callback |
| wrong mix | render offline: `yamaar render project out.wav`; compare with `render_project` in a unit test |
| live differs from offline | `manager_snapshot_parity.rs`, `live_swap_state.rs`, `live_swap_crossfade.rs` |
| a missed deadline | `YAMAAR_RT_PRIORITY`, the benchmark and [../development/PERFORMANCE.md](../development/PERFORMANCE.md) |

Focused tests: `cargo test -p yamaar-engine`, `cargo test -p yamaar-audio-io`, `cargo test -p yamaar-dsp`, `cargo test -p yamaar-tests --test audio_live --test mixer_render`.

See also [DATA-FLOW.md](DATA-FLOW.md), [MIXER-ROUTING.md](MIXER-ROUTING.md).
