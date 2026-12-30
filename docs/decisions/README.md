# Architecture decision records

Each ADR is a **historical record** of an owner decision. The files are copied here unchanged from the previous `docs/adr/`; they are not edited when the code moves on. "Status" is as written in each file.

| ADR | Title | Status in the file | Realised in |
|---|---|---|---|
| [0001](ADR-0001-adopt-master-architecture.md) | Adopt the Master Architecture direction | Accepted, design pending | partly: [../architecture/OVERVIEW.md](../architecture/OVERVIEW.md) |
| [0002](ADR-0002-lane-mute-solo-persistent.md) | Lane Mute/Solo is persistent project state | Accepted | `yamaar-model/src/lanes.rs` |
| [0003](ADR-0003-legacy-insert-zero-bound.md) | Legacy `insert_index = 0` migrates to `Bound(own track channel)` | Accepted | `yamaar-model/src/routing.rs` |
| [0004](ADR-0004-deletion-preserves-content.md) | Deleting a Track or Insert never silently destroys clips or assets | Accepted | `yamaar-model/src/delete.rs` |
| [0005](ADR-0005-scalable-slots-and-caps.md) | Hosted effect slots and other fixed caps must scale | Accepted, design pending | see ADR-0013 |
| [0006](ADR-0006-format-v21.md) | Project format v21; v1 to v20 stay readable | Accepted; its own text says v22 later supersedes v21 as the written version | `yamaar-project/src/migrate.rs` |
| [0007](ADR-0007-state-manager.md) | One Project State Manager owns the authoritative Project | Accepted; ownership flipped for project state and history, remaining families go through derivation | [../architecture/PROJECT-MANAGER.md](../architecture/PROJECT-MANAGER.md) |
| [0008](ADR-0008-format-v22.md) | Project format v22 (typed Channel Rack) | Accepted (implemented; Windows/macOS not verified) | `yamaar-model/src/rack.rs` |
| [0009](ADR-0009-init-mode.md) | Init Mode (`creationMode`): storage, consumers, isolation | Accepted | `yamaar-model/src/creation.rs` |
| [0010](ADR-0010-settings-commands.md) | Transport and track settings are typed commands | Accepted; extends 0007 | `yamaar-edit` |
| [0011](ADR-0011-audio-stream-recovery.md) | Audio stream recovery policy | Accepted | [../architecture/AUDIO-ENGINE.md](../architecture/AUDIO-ENGINE.md) |
| [0012](ADR-0012-gesture-boundary.md) | Gesture boundary: the view proposes, the ProjectManager decides | Accepted; supersedes the "mirrored" paragraphs of 0010 | `yamaar-edit/src/manager/derive.rs` |
| [0013](ADR-0013-no-fixed-limits.md) | No arbitrary fixed limits; history bounded by memory | Accepted | `MAX_INSERT`, `history_budget_bytes` |
| [0014](ADR-0014-shared-memory-sealing.md) | Host/worker shared block is a sealed, private, anonymous file | Accepted | `yamaar-shm` |
| [0015](ADR-0015-macos-fixed-size-shm.md) | macOS fixed-size shared memory | accepted (compile-checked only; **not run on macOS**) | `yamaar-shm` |
| [0016](ADR-0016-beat-station-sample-channel.md) | Beat Station sample channel | Accepted; model, commands, engine voice (native pitch) and the Dashboard button implemented; root-note pitching and a sample-channel editor not started | `yamaar-model/src/rack.rs`, `yamaar-edit/src/manager.rs`, `yamaar-engine/src/rack.rs`, `yamaar-engine/src/offline/live.rs`, `yamaar-ui/src/app/dashboard_samples.rs` |
| [0017](ADR-0017-projects-library-folder.md) | Projects library folder (C-b), a Rust-only enhancement beyond JUCE parity | Accepted (implemented) | `crates/yamaar-app/src/browser_source.rs`, `crates/yamaar-ui/src/browser.rs` |
| [0018](ADR-0018-shared-studio-beat-lab-clips.md) | Studio and Beat Lab share one project; a lane clip is shown by a category Studio track | Accepted; two-workspace parts superseded by 0032 | `crates/yamaar-ui/src/app/add_track.rs` |
| [0019](ADR-0019-yamaar-signature-look.md) | The YamAar Signature look; the layout is locked; Inter is embedded | Accepted (implemented) | `crates/yamaar-ui/src/palette.rs`, `material.rs`, `crates/yamaar-gfx/src/sysfont.rs`, `crates/yamaar-gui-tests/tests/layout_lock.rs` |
| [0020](ADR-0020-fixed-inserts-one-channel-address.md) | Mixer Inserts are fixed channels; every channel has one address (`ChannelRef`) | Accepted (implemented); replaces the rule that an assignment makes a track the strip of an Insert | `crates/yamaar-model/src/strip.rs`, `inserts.rs`, `routing.rs`, `crates/yamaar-ui/src/app/insert_fx.rs` |
| [0021](ADR-0021-beat-station-instruments.md) | Beat Station instruments (synth and plug-in), pitched samples, swing | Accepted (implemented); extends 0016 | `crates/yamaar-model/src/rack_instruments.rs`, `crates/yamaar-engine/src/rack.rs` |
| [0022](ADR-0022-more-built-in-effects.md) | Ten more built-in effects from one table | Accepted (implemented) | `crates/yamaar-fxparams/src/kit.rs`, `crates/yamaar-dsp/src/kit.rs` |
| [0023](ADR-0023-markers-crossfades-real-waveforms.md) | Arrangement markers, crossfades, the real waveform in every clip | Accepted (implemented) | `crates/yamaar-model/src/markers.rs`, `crates/yamaar-ui/src/arrangement.rs`, `crates/yamaar-app/src/gui/studio_shell/clip_waves.rs` |
| [0024](ADR-0024-live-beat-station-keyboard.md) | Beat Station channels are played live from the keyboard | Accepted (implemented); extends 0021 | `crates/yamaar-engine/src/offline/live_voice.rs`, `crates/yamaar-ui/src/app/settings_ui.rs` |
| [0025](ADR-0025-automation-clips-and-control-strip.md) | Automation clips; one strip for every curve; one menu on every control | Accepted (implemented); extends 0020 | `crates/yamaar-model/src/autoclip.rs`, `crates/yamaar-ui/src/strip.rs`, `app/controls.rs` |
| [0026](ADR-0026-tempo-track.md) | The tempo can change inside a song | Accepted (implemented) | `crates/yamaar-model/src/tempo.rs`, `crates/yamaar-ui/src/app/tempo.rs` |
| [0027](ADR-0027-takes.md) | Takes, and choosing the best parts of them | Accepted (implemented) | `crates/yamaar-model/src/takes.rs`, `recorded.rs` |
| [0028](ADR-0028-midi-learn.md) | MIDI learn | Accepted (implemented) | `crates/yamaar-model/src/midimap.rs`, `crates/yamaar-app/src/device_host.rs` |
| [0029](ADR-0029-one-project-copy-on-write.md) | One project in memory: copies share it until they are written; the interface keeps one shared handle | Accepted (implemented); changes 0012 (the view's two copies) | `crates/yamaar-core/src/shared.rs`, `crates/yamaar-ui/src/app/history.rs`, `crates/yamaar-edit/src/manager/parts.rs` |
| [0030](ADR-0030-clips-without-a-track.md) | Clips without a track: where they are and the ways back | Accepted (implemented); builds on 0004, 0018 | `crates/yamaar-model/src/unassigned.rs`, `crates/yamaar-ui/src/app/unassigned.rs`, `strip.rs` |
| [0031](ADR-0031-live-instruments-per-track.md) | Live notes play the instrument of their track; monitoring follows the input's clock | Accepted (implemented); extends 0024 | `crates/yamaar-engine/src/offline/live_voice.rs`, `crates/yamaar-audio-io/src/live_notes.rs`, `monitor_ring.rs` |
| [0032](ADR-0032-studio-only-workflow.md) | One workflow, Studio; Beat Lab Mode removed | Accepted | `crates/yamaar-model/src/lanes.rs` |

(The old index in `docs/adr/README.md` stopped at 0014; 0015 exists and is listed here.)

## Reading notes

* The ADRs cite documents of the previous documentation set (`docs/MASTER_ARCHITECTURE/*`, `PROGRESS.md`, `FILE_BY_FILE_PLAN.md`, `CAMPAIGN_*_AUDIT.md`, `ROADMAP.md`, `VISION.md`). Those files were removed from the active tree in the documentation rebuild; they are preserved in the documentation backup that accompanies the delivery. The binding content of those documents is in the ADRs themselves; current facts are in [../architecture/](../architecture/OVERVIEW.md).
* "Nothing in these records means the behaviour exists today": check [../status/IMPLEMENTATION-STATUS.md](../status/IMPLEMENTATION-STATUS.md).
* A decision is changed only by a **new** ADR that supersedes it. Implementation work cites the ADR it realises.
* Format version history is in [../architecture/SERIALIZATION.md](../architecture/SERIALIZATION.md).
