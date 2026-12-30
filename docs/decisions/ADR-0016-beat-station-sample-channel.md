# ADR-0016: Beat Station sample channel

- **Status:** Accepted (2026-12-11). Decisions 1, 2, 6 and part of 7 (format, model, typed commands, undo/redo,
  migration) are **implemented and tested**. The engine voice and live/offline parity (decisions 3, 4), loading and
  missing-file handling at render time (decision 5) and the Dashboard "Add to Beat Station" wiring were added on
  2026-12-12 (see "Amendment 2026-12-12" at the end). Root-note pitching and a sample-channel editor are **not
  implemented**.
- **Date:** 2026-12-10; amended 2026-12-11.
- **Scope:** Roadmap section 5c ("Add to Beat Station (sample channel)"). (As first written: the button reported that
  the engine could not play samples. That is no longer true; see "Amendment 2026-12-12".)

## Context

The JUCE application adds a Beat Station channel that plays a sample (`project.addRackChannel(RackSource::Sample, {}, key)`). The Rust build cannot:

- `Channel.source` is a string. The built-in sources are the five drum voices and `synth` (`crates/yamaar-model/src/rack.rs`, `crates/yamaar-ui/src/rack.rs`).
- `yamaar-engine` has drum voices (`yamaar-dsp`) and the synth, and no sample voice.
- Audio decoding exists in `yamaar-media`. Decoded audio is cached in `yamaar-engine/src/offline/cache.rs` and the app keeps assets in `crates/yamaar-app/src/assets.rs`.

Adding a sample source changes the project file, so it needs this ADR (AGENTS §8). The current written format is v22 (`TARGET_VERSION` in `yamaar-project/src/migrate.rs`). Versions 1 to 22 must stay readable.

## Decisions proposed

### 1. Project format and backward compatibility

- The sample source is a new value of the rack channel's source, written as version 23. It is not a rewrite of the rack section.
- The rack model keeps `raw` (unknown keys survive, as today). A v22 file has no sample channels, so it loads unchanged.
- A v22 build opens a v23 file read-only (`Project::is_newer_than_known`), as the rule for newer files already requires. It never writes a v23 file.
- A legacy file is upgraded only through `save_upgraded`, which keeps `<file>.v22.bak`.
- Fixtures: a v22 file with no sample channel, and a v23 file with one, each with a golden comparison.

### 2. Sample channel representation

A sample channel stores:

- `sample`: the asset key (a relative path inside the project's asset set, or the imported file's key).
- `start` and `length` in frames (default: the whole sample).
- `gain` in linear units, clamped to a stated range.
- `root` (the pitch the sample plays at unless the step changes it; default: unpitched).

The step grid, mute and solo stay as they are for drum channels. Nothing about the sample is stored as audio data in the project file.

### 3. Audio-thread real-time safety

Per AGENTS §7, in `LiveEngine::process` and below:

- The sample voice reads a decoded buffer that was built off the audio thread. Loading, decoding and resampling happen on the control side. The audio thread receives a new renderer through the existing lock-free swap, never a decode.
- The voice has no allocation, no file or network I/O, no logging, and no blocking lock. Shared state comes only through lock-free rings and atomics.
- A missing or unreadable sample is detected before the swap. The voice is then not built, and the channel is silent. The audio thread never sees the error.

### 4. Live and offline playback consistency

- The same voice code renders both live and offline (`yamaar-engine/src/offline`).
- Parity tests render the same project both ways and compare the output sample for sample (or within a stated tolerance if the resampler differs).
- Any change to sound needs a parity test, per AGENTS §7.

### 5. Sample loading, caching and missing-file handling

- Loading is triggered when the channel is added or when the project opens. The decoded data goes into the existing prepared cache. The cache is keyed by asset key and file state, so a changed file is decoded again.
- A missing file does not stop the project from opening. The channel shows "missing sample", stays silent, and keeps its stored key so the file can be restored. This follows ADR-0004: deletion and loss never silently destroy content.
- A decode error is reported in the status line, and the channel is kept.
- The cache has a memory budget and never holds more than the project needs (ADR-0013: no arbitrary fixed counts, bounded by memory).

### 6. Undo, redo and serialization

- Adding a sample channel is one typed command, `AddRackChannel` with source `Sample`. It has an inverse (remove the channel), per AGENTS §6.
- Changing a sample's gain, start or length is one command per gesture.
- An undone add gives back the project file byte for byte, as the model promises.
- The command is validated all-or-nothing: an unknown or unreadable key is refused with no history entry.

### 7. Migration and regression testing

Tests to add with the implementation (none are added by this ADR):

- Model round trip of a sample channel (v23).
- Migration: a v22 project without sample channels loads and saves unchanged, byte for byte.
- A v22 build reads a v23 file read-only and does not write it.
- Engine: a step triggers the sample (non-silent output, expected length).
- Live and offline parity for the sample voice.
- Missing file: the project opens, the channel is silent and shows the missing state, and nothing is deleted.
- Undo and redo of add, gain and remove, with the file restored byte for byte.
- The Dashboard action creates one sample channel.
- An unreadable file gives an error and no channel.

## Consequences

- This is a format change, so it can only ship with a backup-before-write rule and golden fixtures.
- The engine work is the largest part (a new voice on the audio side). It is not started here.
- Until accepted, the Dashboard keeps its honest "cannot play samples" status. Roadmap section 5c stays MISSING.

## Out of scope

- Time-stretching or pitch-shifting beyond the `root` field.
- Sample editing (trim UI, waveform editing).

## Amendment 2026-12-11: model, format and commands implemented

Decisions 1, 2 and 6, and the model/migration part of 7, are implemented exactly as designed above, with one
clarification derived from the existing save path (AGENTS §8 lets an ADR fix an underspecified detail against actual
source behaviour):

- **Version is per-project-content, not a blanket bump.** `yamaar_project::migrate::TARGET_VERSION` (the version an
  ordinary save or migration writes) stays **22**. `yamaar_model::project::SAMPLE_CHANNEL_VERSION` (23) is written
  only by `rack::add_channel` at the moment a sample channel is actually added (`p.version =
  p.version.max(SAMPLE_CHANNEL_VERSION)`), never by a generic save. A project that never gets a sample channel keeps
  writing 22, byte for byte, exactly as decision 1 requires ("a v22 file with no sample channels loads unchanged" —
  which only holds if an unrelated save does not also bump every project to 23). `MAX_KNOWN_VERSION` (what this build
  can read without the "newer than known" read-only flag) is now 23; a version genuinely beyond what this build
  understands is 24, not 23.
- `Channel` gained `sample` (asset id, project-local — not a path, so it rides the project's existing asset
  management, unlike JUCE's absolute `samplePath`), `sample_start`, `sample_length` (0 = "the whole sample"),
  `sample_gain` (linear, clamped to 0.0..=1.25, the same range as the channel's own `volume`), and `sample_root`
  (`Option<i64>`; `None`, not written, is unpitched). All five read and write through the existing diff-against-raw
  `Channel::to_obj`, so an ordinary (non-sample) channel writes none of the new keys — confirmed by test.
- `rack::add_channel` takes the asset id and refuses (nothing changed, no history entry) when `source == "sample"`
  and the id is empty or not one of the project's own `Project.assets` — a pure in-memory check; a *decode* failure
  (bad file content) is necessarily a later, app/engine-layer concern, outside what `yamaar-model` can see.
- `assets::referenced_assets` now also counts a sample channel's asset as used, so `prune_unused_assets` never
  deletes a sample channel's asset out from under it merely because no clip currently plays it (ADR-0004).
- Editing start/length/gain/root is `ProjectCommand::SetSampleParams` (new), not a field added to the existing,
  `Copy`, universal `ChannelParams`/`SetChannel` (which stays volume/pan/mute/solo for every channel kind).
  `AddChannel` gained one field, `sample: Option<String>`, `None` for every other source; the two existing call
  sites and all `rack_caps_data_safety.rs` test call sites were updated.
- **Undo/redo needed no new code.** `ProjectManager::run`'s generic path (clone the project, apply, diff with
  `Delta::between`) already gives `AddChannel`, `DeleteChannel`, `SetChannel` and now `SetSampleParams` an exact,
  byte-for-byte undo for free, the same as any other command not special-cased for Track/DeleteInsert/DeleteClip.
- Tests: `yamaar-model` (`rack::tests::a_sample_channel_round_trips_and_an_ordinary_channel_writes_no_sample_keys`,
  `a_missing_sample_asset_is_refused_whether_absent_or_empty`); `yamaar-edit`
  (`sample_channel_commands_validate_bump_the_version_and_undo_exactly`); `yamaar-project`
  (`migrate::tests::migrating_a_project_without_a_sample_channel_stays_at_target_version`); an existing test
  (`a_newer_file_is_refused_and_a_cycle_is_refused`) was corrected to use `MAX_KNOWN_VERSION + 1` rather than
  `TARGET_VERSION + 1` for "a version this build cannot read", since those two are no longer the same number.
- **Not implemented**: the audio-side voice (decision 3), live/offline parity (decision 4), loading/caching/missing-
  file handling (decision 5), and the Dashboard's "Add to Beat Station" button, which still reports that the engine
  cannot play samples — a channel can now be created and persisted with real asset validation, but nothing renders
  it. This is the largest remaining part of the ADR, exactly as the original "Consequences" section anticipated
  ("The engine work is the largest part... It is not started here").

## Amendment 2026-12-12: voice, parity and the Dashboard button

- **Engine (decisions 3, 4, 5).** `yamaar_engine::rack::plan` produces a `SampleHit` per step; `offline::build` resolves each
  distinct asset off the audio thread, converts its rate with `resample_hq` when it differs and caches the result; a missing
  asset adds the warning `rack channel sample '<id>': asset not found; channel is silent` and drops that channel's hits.
  `Renderer::render_live` (shared by live and offline, `render_chunk` delegates to it) mixes the cropped (`sampleStart`,
  `sampleLength`) and trimmed (`sampleGain`) hit allocation-free. **Every hit plays at native pitch**: `sampleRoot` is stored
  and ignored by the voice (pitched playback needs a resampling voice per note; not built).
- **Loaders (correction, 2026-12-12).** The engine voice alone did not make the channel audible: every asset loader read only the assets a clip uses. They now also read `yamaar_model::assets::sample_channel_assets`. Verified by `crates/yamaar-app/tests/sample_channel_playback.rs` (Linux). The `yamaar-plugin-run` loader edit is UNVERIFIED (not compiled after the edit).
- **Dashboard.** "Add to Beat Station" adds the chosen sample as a Sample channel of the open project. Refused, with a status
  line and no change: no sample chosen; no project open; a file the host cannot read (named in the message). A file not yet in
  the project is listed and its channel made by `ProjectCommand::AddSampleChannel { name, colour, asset }`, **one** atomic,
  validated step (refused when the asset id names a different file): two commands do not work, because an asset no clip or
  channel uses is pruned at the next view sync (`take_unused_assets`). A file the project already lists is reused through
  `AddChannel`. One undo removes the channel and a newly listed asset exactly. `BrowserSource::audio_info` (default `None`)
  lets the host describe the file without the UI decoding audio, which keeps the crate boundary of AGENTS.md section 4.
- **Tests.** `yamaar-engine/tests/sample_channel_render.rs` (whole sample, crop and gain ratio, rate conversion, missing
  asset silent with a warning); `yamaar-edit` `add_sample_channel_lists_the_asset_and_makes_the_channel_as_one_undoable_step`;
  `yamaar-gui-tests/tests/dashboard_features.rs` (no selection, no project, success with one-step undo, the same file twice
  reusing its asset, a missing file refused by name).
- **Still not implemented:** root-note pitching, a sample-channel editor (start/length/gain/root have a command but no UI), and
  a missing-file marker on the channel row (only the render warning and the refusal at add time exist). Windows and macOS were
  not run.
