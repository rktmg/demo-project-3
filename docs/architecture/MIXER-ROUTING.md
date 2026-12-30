# Mixer, Inserts, routing and the Channel Rack

**Crate:** `yamaar-model` (rules), `yamaar-engine` (rendering order), `yamaar-ui` (views) · **Decisions:** ADR-0002, ADR-0003, ADR-0004, ADR-0005, ADR-0013, ADR-0020, ADR-0021.

## The three kinds of strip

| Concept | Where it lives | Notes |
|---|---|---|
| **Studio track strip** | the `Track` record: `volume`, `pan`, `mute`, `solo`, `effects: Vec<Effect>`, `sends: Vec<Send>`, `parent_id` (`crates/yamaar-model/src/track.rs`) | creating a Studio track creates its strip: the strip *is* the track record, so no separate step is needed. `TrackKind` distinguishes audio, MIDI, folder, return, master and pattern tracks |
| **Mixer Insert** | a number `InsertNo` (`yamaar-model/src/ids.rs`). If a track carries `insert_number == N`, Insert N *is* that track's strip; otherwise it is a stand-alone Insert described by `Project::inserts` (`InsertRec`, `beatLabInserts`) or `Project::insert_channels` (`beatLabInsertChannels`) | `crates/yamaar-model/src/inserts.rs`, UI `crates/yamaar-ui/src/insert_mixer.rs`, `insert_selector.rs`, `app/insert_strips.rs` |
| **Legacy lane** | data of projects made with the removed Beat Lab view; `Project::beat_lab_lanes` (`LaneInfo`), `Clip::beat_lab_lane`, `Track::beat_lab_lane` | `crates/yamaar-model/src/lanes.rs`. No screen and **no mixer strip**; a stored lane Mute / Solo still silences (ADR-0032) |

**Legacy lanes and Mixer Inserts are independent.** A clip plays through the Insert it is assigned to by number, not through its lane.

## One address for every channel (ADR-0020)

`yamaar_model::routing::ChannelRef` (`TrackStrip(id)` or `Insert(n)`) is what every effect, send, side-chain and automation command takes; `yamaar_model::strip` finds or makes the record behind it (`strip`, `edit`, `prune_insert`). **Assigning a clip to an Insert changes only the clip**: an Insert is a fixed channel, and a track that carries an `insert_number` comes from an older project. For the engine a stand-alone Insert is a render-only track with the id `virtual_base + n`; the base is far above every track id, so that a hosted plug-in on an Insert keeps its key (strip id, effect id) when tracks are added. Instrument channels of the rack get render-only MIDI strips in the same step (`route_inserts` calls `rack_instruments::expand`).

## No arbitrary insert cap

`yamaar_model::inserts::MAX_INSERT` is `1_000_000_000`: a defined numeric bound that removes the former small caps, **not** "mathematically unlimited" (ADR-0013). Strips are sparse; strip N exists for every N up to the highest number anything uses plus scrolling room. The 128-insert cap does not exist in the source (`grep -n "128" crates/yamaar-model/src/inserts.rs` finds nothing about a cap). Rack caps are separate: `rack::MAX_CHANNELS` = 32 channels and `patterns::MAX_PATTERNS` = 64 patterns (creation only; larger files still load and round-trip: `crates/yamaar-tests/tests/rack_caps_data_safety.rs`).

## Where a clip plays: `Assignment`

`yamaar_model::routing::Assignment` is `Bound(ChannelRef)` (a track strip or an Insert) or `Unassigned`. An **Unassigned** clip (`track_id == -1`) keeps its content and plays to the Master (ADR-0003/ADR-0004; the ProjectManager validator treats `trackId == -1` as legal). `resolve_assignments` / `validate_routing` implement the resolution; `RoutingReport` says what a migration had to decide (own track, shared Insert, stand-alone Insert, implied channels, Unassigned).

## Legacy lane clips (ADR-0018, ADR-0032)

Older projects can hold clips that were placed on a lane and have no track. `lanes::bind_legacy_lane_clips` gives each a category track when the project is opened, so Studio shows and plays it. `DeleteInsert` removes a channel and clears the routing of clips and rack channels; the track and the clips stay. `ClearClipInsert` only unroutes one clip.

## Deleting never destroys content (ADR-0004)

`DeleteInsert` keeps the clips (routed to no Insert); `DeleteTrack` keeps clips as Unassigned; `DeleteTrackAndClips` is the explicit destructive form; deleting a **lane** from its header menu removes that lane's clips and says so. The commands are variants of `ProjectCommand` in `crates/yamaar-edit/src/manager.rs`; the model functions they call (`delete_insert`, `delete_track`, `delete_track_and_clips`, `delete_clip`) are in `crates/yamaar-model/src/delete.rs`.

## Lane Mute/Solo (ADR-0002)

Lane Mute and Solo are project state and apply in every workspace (`lanes::clip_silenced_by_lane`). Only an isolated render (`Project::lanes_bypassed`, a runtime flag that is neither saved nor compared) ignores them. A track's Mute never touches an Unassigned clip.

## Channel Rack and patterns (v22)

`yamaar_model::rack`: `Rack` (`Rack::read` / `write` convert to and from `Project.raw["rack"]`), `Channel`, `Pattern`, `Row`, `Step`, `NoteSet`, `NoteRec`, `ChannelParams`, `Output { Master | Track | Insert }`. Pattern clips refer to patterns; linked copies and make-unique are in `patterns.rs`. Playback: `yamaar-engine/src/rack.rs` (`RackPlan`) turns pattern clips into built-in drum and sample voices with per-channel volume/pan/mute/solo/routing; synth and plug-in channels are MIDI strips instead (`yamaar-model/src/rack_instruments.rs`, ADR-0021). UI: `yamaar-ui/src/beatstation.rs`, `app/rack_ui.rs`, `app/rack_typed.rs`.

## Routing graph rules

* Sends go to Return tracks (`ProjectCommand::AddSend`); a send that would make a cycle is refused (`CommandError::Cycle`).
* Folder cycles are broken first when the engine builds its order; a processing-order plan and delay compensation come from `yamaar-engine/src/pdc.rs` (`PdcPlan`).
* Side-chains: `ProjectCommand::SetSidechain`; `crates/yamaar-tests/tests/sidechain.rs`.

## Tests

`crates/yamaar-model/tests/p0_routing_characterization.rs`, `mixer_reference.rs`; `crates/yamaar-tests/tests/mixer_render.rs`, `mixer_inserts_render.rs`, `p1_scale_and_unassigned.rs`, `round2_unassigned_interaction.rs`, `init_mode_isolation.rs`, `no_fixed_limits.rs`; `crates/yamaar-app/tests/mixer_insert_workflow.rs`, `legacy_beat_lab_inserts.rs`, `track_out_insert.rs`, `insert_chain_render.rs`; `crates/yamaar-gui-tests/tests/all_inserts_mixer_look.rs`, `studio_inserts_shell.rs`, `mixer_graph_shell.rs`, `unassigned_routing_shell.rs`.

## Debugging routing

1. Write the smallest project that shows the problem (`yamaar-gui --write-sample-project` gives a template) and run `yamaar render in.yamaarproject out.wav`.
2. Print `yamaar_model::routing::resolve_assignments` for it in a unit test; read the `RoutingReport`.
3. If the sound differs between live and offline, compare with `crates/yamaar-tests/tests/manager_snapshot_parity.rs`.

## Do not change casually

`routing.rs` (resolution order and ADR-0003 reporting), `lanes.rs` (legacy lane data), and the rule that **no code outside `default_template` reads `creationMode`** (a source-scan test in `yamaar-tests` enforces it).

See also [../user-guide/MIXER.md](../user-guide/MIXER.md), [../user-guide/BEAT-STATION.md](../user-guide/BEAT-STATION.md).
