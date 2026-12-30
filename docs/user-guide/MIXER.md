# Mixer

Open it from **View > Mixer** (lower-zone **Mixer** tab). Status: **IMPLEMENTED** (Linux, headless). **Mixer Graph** (View > Mixer Graph) shows routing as a graph.

## Studio Mode

Each **track has its own strip**: volume fader, pan, mute, solo, record arm, input selection, an effect chain, sends and an output ("OUT" box with a menu). Return tracks show "Sends" where a track has its input and have no record arm. The **Master** strip is at the end. Meters are live (strip meters, Master meters, effect IN/OUT meters, compressor gain reduction, EQ spectrum).

* **Sends:** a track menu "Sends" submenu adds/removes sends to Return tracks; a send that would create a cycle is refused.
* **Side-chain:** a compressor key can be taken from another track.
* **Folders** group tracks; a track's output can go to a folder or to the Master.
* **Delay compensation** is graph-aware (`yamaar-engine/src/pdc.rs`), including hosted plug-in latency.

## Mixer Inserts

A clip or rack channel can be sent to a **Mixer Insert** by number. **View > All Mixer Inserts** shows all of them (any number up to 1,000,000,000, no 128 limit); otherwise the Inserts in use are at the end of the mixer. Insert chains hold built-in effects, installed effect plug-ins and sends; every fader, pan, send and effect knob can be automated ([PLAYLIST.md](PLAYLIST.md)). See [BEAT-STATION.md](BEAT-STATION.md), [../architecture/MIXER-ROUTING.md](../architecture/MIXER-ROUTING.md).
## One menu on every control

Right-click a fader, a pan, a send level or an effect knob for its automation lane, a new automation clip and MIDI learn ([PLAYLIST.md](PLAYLIST.md), [MIDI.md](MIDI.md)).

## What is not present

The keyboard plays one instrument at a time: the selected Beat Station channel or the armed MIDI track. There is no hardware-verified meter latency, and the mixer routing graph has no tooltips (the strips, sends and Mixer Inserts have them; see [../architecture/TOOLTIPS.md](../architecture/TOOLTIPS.md), not yet built or tested).

Source: `crates/yamaar-ui/src/mixer.rs`, `insert_mixer.rs`, `mixer_graph.rs`, `sends_editor.rs`, `app/insert_strips.rs`, `app/sends.rs`, `app/track_output.rs`, `app/meters.rs`.
