# ADR-0022: Ten more built-in effects from one table

Status: Accepted (owner's request of 2026-12-25)

## Context
The built-in effects were EQ, compressor, reverb, delay and pitch correction. A mix could not be finished without a plug-in: there
was no limiter, no gate, no saturation, no modulation. Each effect was written out in five places (kinds, ranges, texts, knobs, DSP).

## Decision
1. Limiter, Gate, Saturator, Bit Crusher, Auto Filter, Chorus, Flanger, Phaser, Tremolo / Auto-pan and Utility.
2. **One table describes them** (`yamaar_fxparams::kit::KITS`): tag, name, kind, display and parameters with range, default, unit and
   steps. The editor, the menus, the automation text, the defaults and the DSP read it. A new effect of this kind is one entry and one
   `process` function.
3. The DSP is written for this project from the textbook forms (`yamaar_dsp::kit`): no code or table was taken from another program.
4. The rules of the other effects hold: no allocation, lock or log while processing, denormals and invalid input handled, the same
   result for any block size, reported latency (the limiter looks 2 ms ahead), side-chain key for the gate.

## Consequences
- New values of `effect.kind`. A version from before keeps such an effect in the file and does not process it.
- The effects are under "More effects" in the "Add" menus, so that the entries that were there stay in their places.
- The Browser's Effects page does not list them yet.
