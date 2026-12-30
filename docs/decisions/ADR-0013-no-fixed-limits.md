# ADR-0013: No arbitrary fixed limits; history bounded by memory

Status: Accepted (Campaign 9)

## Context
Studio Mode carried fixed caps: 512 tracks, 16 sends per track, 32 effects per track, a fixed-size UI array for expanded devices, packed menu ranges (16 sends, 30 inserts, 16 hosted slots), a 256 total-send guard, a Beat Lab lane cap (4096), a mixer-graph node cap (4096), silent truncation of automation / clip-edit data, and an undo history of 60 steps (manager and demo). They were enforced in validation and in the UI, so a larger project could not be built, loaded or edited even when the machine could hold it.

## Decision
1. A capacity is a property of the machine, not of the product. Growth of tracks, sends and effects goes through `yamaar_core::capacity::try_grow` (`Vec::try_reserve`): when the allocator refuses, the command is refused with an error and the project is untouched.
2. Validation checks structure (ids, references, ranges of values), never counts.
3. The undo history is bounded by an estimated byte budget (`ProjectManager::with_budget`; default `history_budget_bytes()` = MemAvailable / 8, at least 32 MiB; 256 MiB when the OS cannot tell). The newest step is always kept. `with_limit(n)` (step count) remains for callers and tests that want it.
4. Presentation state that used to be an array (`device_expanded`) is a growable `Vec<bool>`.
5. Menu ids are packed (3 tag bits + 29-bit payload), so no id range limits the number of rows.
6. The demo (not project-backed) Studio keeps its own `Mix` snapshot stack, bounded by the same memory budget. It is never consulted when a project is open, it is cleared on every demo-to-project and project-to-demo transition, and unsaved changes of the project being replaced are first written as a recovery copy, so no data is lost on a transition and there are never two competing histories.
7. Beat Lab Mixer Inserts, Playlist tracks and Beat Lab lanes stay independent and unbounded (up to the id space, `MAX_INSERT` = 1e9).

## Consequences / genuine constraints
- Memory is finite. Rust aborts on out-of-memory in code that does not use `try_reserve`; only the growth paths above are fallible. Windows and macOS have no available-memory query in `capacity.rs` yet, so they use the 256 MiB fallback budget (Linux only reads /proc/meminfo).
- CPU is finite: 1500 tracks render offline correctly but a single render thread cannot meet a 5.3 ms block budget (see docs/MASTER_ARCHITECTURE/CAMPAIGN_9_AUDIT.md section 4). This is measured, not capped.
- Menu encoding: a hosted-plug-in slot index must be below 2^17 and a parameter index below 256 in the lane menu; documented bound, not a product cap.
- Remaining constants are safety bounds on untrusted input, presentation limits, or protocol limits; they are listed with their class in CAMPAIGN_9_AUDIT.md section 2.

## Amendment 2026-12-11: Channel Rack channels
Owner decision, applied to the Rust implementation:
- `yamaar_model::rack::MAX_CHANNELS` is **64** and bounds creating a channel only (`add_channel`, and the UI's `Rack::add_channel` which reads the same constant). Creating channel 65 is refused with "A rack keeps at most 64 channels." and changes nothing.
- Validation no longer counts channels. A project with more than 64 channels (written by another tool or an earlier version) loads, validates with no channel problem, edits, saves and round-trips with every channel kept. Nothing is truncated or dropped. JUCE's behaviour of dropping channels above 64 on load is deliberately not copied.
- Projects with 32 or fewer channels are unchanged. The project format stays version 22; no migration is needed.
- Channels stay independent of Beat Lab Playlist tracks and Mixer Inserts. Creating or deleting a channel never creates or deletes an insert.
- Verified by `crates/yamaar-tests/tests/rack_caps_data_safety.rs` (33, 64 and 65 channels: validation, exact round trip, refusal without mutation, exact undo). Performance of a 64-row Beat Station on real hardware is **UNVERIFIED**.
- The pattern cap (64) and the Mixer Insert bound are unchanged by this amendment.

## Current verified behaviour
`crates/yamaar-tests/tests/no_fixed_limits.rs` (6 tests): 1500 tracks / 40 sends / 120 effects validate, save, load and round-trip; manager undo/redo exact; offline render of 1500 tracks; 100-effect render; Beat Lab 1,000,000 lanes and 3000 inserts; byte-bounded undo. `gesture_undo.rs`, `demo_history_shell.rs` cover the demo history. Linux only.
