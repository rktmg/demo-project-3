# ADR-0026: The tempo can change inside a song

Status: Accepted (owner's request of 2026-12-26)

## Context
A project had one tempo. The engine computed every position as beats times one number, in many places.

## Decision
1. **A tempo change stands on a beat and holds until the next one.** `settings.bpm` stays the tempo at the start. The changes are in
   the optional root key `tempoChanges` (`[{beat, bpm}]`, 20 to 300 BPM). The format version stays 22; older versions keep the key and
   play the whole song at its first tempo.
2. **Beats stay the unit of the timeline.** Clips, notes, markers and automation do not move when a tempo changes; they sound earlier
   or later.
3. **One clock** (`yamaar_model::tempo::Clock`) turns beats into time, for the engine, the ruler, waveforms, recording, export and MIDI
   clock.
4. **The renderer keeps one constant tempo inside.** `Clock::flatten` gives it a copy of the song whose beats are stretched so that
   everything falls on its right moment at that tempo. A project without a change takes the old path and sounds the same, bit for bit.
   Tempo-synced effects and hosted plug-ins get the real tempo and the real song position of every block.
5. **Audio that follows the tempo** (an edit with *tempo sync*) is stretched piece by piece. Other audio keeps its speed, so the beats it
   covers depend on where it stands.
6. **On screen**: tags on the ruler. The ruler's menu adds and deletes, a drag moves, a double-click edits. The tempo box of the header
   shows and edits the tempo at the playhead.
7. In PAT mode the pattern plays at the first tempo: a pattern has no place in the song.
8. MIDI export writes all tempos.

## Consequences
- Not done: gradual changes (ramps), changes of the time signature, reading more than the first tempo of an imported MIDI file.
- A frozen track is audio. After a tempo change it must be frozen again; its button says so as after any other edit.
