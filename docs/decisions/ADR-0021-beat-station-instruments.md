# ADR-0021: Beat Station channels can be instruments; pitched samples; swing

Status: Accepted (owner's request of 2026-12-25)

## Context
A Beat Station channel played one of the built-in drums or a sample at its recorded pitch. "Synth" could be added but was silent, a
channel with only Piano Roll notes was silent, and there was no way to use an instrument plug-in there. Beat Lab is meant to be a
workflow in the manner of a pattern-based studio, where the channels *are* the instruments.

## Decision
1. **An instrument channel is a MIDI strip for the engine.** `yamaar_model::rack_instruments::expand` turns such a channel into a
   render-only track: its steps and notes from every pattern clip become MIDI clips, its volume and pan are the fader, and it plays
   into its Output. It goes through the same code as a MIDI track in Studio Mode. The strips are never stored and never shown.
2. **Two kinds**: `source: "synth"` (Nebula Synth) and `source: "plugin"` with a hosted instrument. The plug-in is the same effect
   record a MIDI track has, under the channel's key `instrument`.
3. **A step plays the channel's root note** (`rootNote`, C5 = 60 unless set); a note from the Piano Roll plays its own pitch.
4. **New sample channels have a root of C5** (`sampleRoot`), so notes play the sample at their pitch. Steps play it as recorded. A
   channel saved without a root stays unpitched, so no old project changes its sound.
5. **Swing belongs to the pattern** (`swing`, 0 to 1): every second step comes later, by half a step at most. Notes are not moved.

## Consequences
- The keys are optional and additive; the format version stays 22. A version from before keeps them and plays such a channel silent
  with a warning, as it did for "synth".
- Muting a pattern track, a lane or the channel, and soloing channels, apply to instruments as to drums.
- Not done: playing a Beat Station instrument live from a keyboard, several outputs of one plug-in, automation of its parameters.
