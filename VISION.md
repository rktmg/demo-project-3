# YamAarStudio: product vision and current boundary

## Product identity

YamAarStudio is a digital audio workstation written entirely in **Rust**, in one Cargo workspace with **no third-party crates**: a native desktop GUI (its own window layer, software renderer and widget toolkit), an audio/MIDI engine, project persistence, an edit/undo layer, audio-file decoders and writers, and a VST3 plug-in hosting subsystem.

The direction is a cross-platform music-production environment for arranging, beat creation, MIDI editing, audio recording and editing, mixing, effects, instruments and rendering. That describes a goal, not a certificate: [docs/status/IMPLEMENTATION-STATUS.md](docs/status/IMPLEMENTATION-STATUS.md) says what exists.

## Two workflows over one project

* **Studio Mode** is the **linear arrangement** workflow: tracks, clips on a timeline, a mixer strip per track. Creating a Studio Track automatically gives it its Mixer behaviour. Preserve its identity.
* **Studio Mode is the only workflow** (ADR-0032). Patterns are made in a Channel Rack and placed on the timeline; there is **no** Ableton-style Session View, scene or Clip Launcher.
* **Mixer Inserts are independent of tracks.** They have no arbitrary 128-insert cap (the numeric bound is 1,000,000,000).
* **Switching modes preserves project data.** It changes which rows are shown; nothing is converted or deleted.

These are distinct concepts and one must never silently create, delete or renumber another: Studio track, Playlist lane, Mixer Insert, Channel Rack channel, pattern, clip.

## Principles

1. **Rust only** for application code.
2. **Never lose user data.** Existing project formats (v1 to v22) stay readable; unknown fields survive; legacy files are upgraded only with explicit confirmation and a backup.
3. **Edits are validated, atomic and undoable** as one user action; one owner of project state (PARTIALLY achieved: [docs/architecture/PROJECT-MANAGER.md](docs/architecture/PROJECT-MANAGER.md)).
4. **The audio thread never waits.** Live and offline rendering agree.
5. **Truthful status.** Source-level, cross-target type-check, native-build and hardware evidence are kept apart. Anything not run is UNVERIFIED.

## Boundary at this checkpoint

Linux x86_64 (headless, Xvfb) is the only platform built, run and tested. Windows and macOS code exists and is type-checked only. No real audio device, MIDI device or third-party VST3 plug-in has been used. There is no licence decision and no installer. See [docs/testing/VERIFICATION.md](docs/testing/VERIFICATION.md), [docs/status/KNOWN-LIMITATIONS.md](docs/status/KNOWN-LIMITATIONS.md) and [docs/status/ROADMAP.md](docs/status/ROADMAP.md).

## Reading future plans

A goal belongs in this file or the roadmap and is labelled PLANNED until source and tests demonstrate it. A source-backed capability belongs in the architecture and status pages. A measured result belongs in a dated report with its environment.

NextStudio (https://github.com/BaraMGB/NextStudio) is cited only as a reference for how a DAW project's documentation can be organised; no code, text, assets or architecture of it are used here.
