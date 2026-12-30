# Architecture overview

YamAarStudio is a digital audio workstation written only in Rust: 24 workspace crates, **no third-party crates** (`Cargo.lock` lists nothing else), standard library plus operating-system calls made through the crate's own `extern "C"` declarations. This page is the map; each subsystem has its own page (links at the end).

Status words used in this documentation: **IMPLEMENTED**, **PARTIALLY IMPLEMENTED**, **PLANNED**, **UNVERIFIED** (the code exists but the stated platform or hardware was not run).

## Layers

```
 yamaar-app           application: window shell, devices, files, recording, plug-in glue, CLI   (21k lines)
   |   \
   |    yamaar-window  yamaar-gfx  yamaar-ui     window system + software renderer + widgets and screens
   |
 yamaar-edit          ProjectManager: typed commands, undo/redo, snapshots, gesture boundary
 yamaar-project       JSON read/write, format migration, atomic save, backup, recovery
 yamaar-model         the Project data model and its rules (tracks, clips, inserts, routing, rack, lanes)
 yamaar-core          values, ids, time, limits, errors, diagnostics (no OS, no GUI)

 yamaar-engine        offline + live renderer (mixer graph, automation, delay compensation, export, recording)
 yamaar-dsp           effects and analysis        yamaar-media   audio file formats      yamaar-midi  MIDI files and note maths
 yamaar-audio-io      devices, streams, LiveEngine (the audio callback), transport, capture
 yamaar-midi-io       live MIDI devices
 yamaar-plugin-*      VST3, LV2 and Audio Unit hosting: host (the formats behind one trait), sandbox (protocol, scan), worker (process), shm, engine (mixer integration)
```

The rule that shapes everything: **the GUI crates never depend on the audio engine or device crates, and the audio crates never depend on the GUI.** `yamaar-app` is the only place that knows both sides and connects them (`crates/yamaar-app/src/project_view.rs` says so). The test `crates/yamaar-gui-tests/tests/architecture.rs` enforces it, together with "no third-party crate", "no JUCE reference in the GUI crates" and "unsafe code only in the platform modules".

## The three ideas to hold on to

1. **One owner of project state.** `yamaar_edit::manager::ProjectManager` owns the `Project`, applies typed `ProjectCommand`s all-or-nothing, owns undo/redo and hands out immutable `Arc<EngineSnapshot>`s. See [PROJECT-MANAGER.md](PROJECT-MANAGER.md). Status: **PARTIALLY IMPLEMENTED** as the *only* edit path: the GUI still authors some edits in its own view state and the manager derives typed commands from the difference (ADR-0012).
2. **Round-trip fidelity.** Every model object keeps the ordered key/value list it was read from (`raw`); writing only touches keys whose typed value changed, so unknown fields and key order survive. See [SERIALIZATION.md](SERIALIZATION.md).
3. **The audio thread never waits.** `LiveEngine::process` does no allocation, takes no blocking lock and does no file I/O; control reaches it through lock-free rings and atomics, and a new renderer is built on another thread and swapped in. See [AUDIO-ENGINE.md](AUDIO-ENGINE.md).

## Two workflows on one project

* **Studio Mode** is the linear arrangement workflow: tracks, clips, a per-track mixer strip.
* **Patterns** (Channel Rack / Beat Station) and **Mixer Inserts** are Studio features. There is no second workspace (ADR-0032), no clip launcher and no session view.

Everything works on one `Project`. See [../user-guide/STUDIO-MODE.md](../user-guide/STUDIO-MODE.md), [../user-guide/BEAT-STATION.md](../user-guide/BEAT-STATION.md) and [MIXER-ROUTING.md](MIXER-ROUTING.md).

## Executables

`yamaar-gui` (application), `yamaar` (CLI), `yamaar-plugin-worker`, `yamaar-plugin-scan`, `yamaar-plugin-run`. See [../getting-started/INSTALLATION.md](../getting-started/INSTALLATION.md).

## Reading order

[PROJECT-MANAGER.md](PROJECT-MANAGER.md) → [DATA-FLOW.md](DATA-FLOW.md) → [SERIALIZATION.md](SERIALIZATION.md) → [MIXER-ROUTING.md](MIXER-ROUTING.md) → [AUDIO-ENGINE.md](AUDIO-ENGINE.md) → [GUI-ARCHITECTURE.md](GUI-ARCHITECTURE.md) → [PLUGIN-HOST.md](PLUGIN-HOST.md) → [CRATE-REFERENCE.md](CRATE-REFERENCE.md); also [MEDIA-CODECS.md](MEDIA-CODECS.md) and [NEBULA-SYNTH.md](NEBULA-SYNTH.md). Decisions: [../decisions/README.md](../decisions/README.md).
