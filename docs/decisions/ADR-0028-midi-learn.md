# ADR-0028: MIDI learn

Status: Accepted (owner's request of 2026-12-26)

## Context
Knobs and faders of a MIDI controller reached instruments as controller messages, and could not move anything in the program.

## Decision
1. **Right-click a control, *MIDI learn*, turn a knob**: from then on the knob moves the control. Esc cancels. A control has one knob;
   a knob can move several controls. It works for every control ADR-0025 can automate.
2. **The assignment belongs to the project** (`yamaar_model::midimap`, optional root key `midiControls`:
   `[{cc, channel, target}]`). The format version stays 22; older versions keep the key.
3. **A learned knob does not reach the instruments any more**, so that one turn does not do two things. Every other controller does, as
   before.
4. **One movement is one undo step.** It is over 0.6 s after the last message. With Automation Write on while the song plays, the
   movement is recorded as automation.
5. The control jumps to the knob's position with the first message; there is no pick-up mode.
6. The audio thread is not involved: the device thread collects the last value of each learned knob (`KnobTap`), the interface applies
   it once a frame.

## Consequences
- Not done: learning notes or buttons for transport and mute, 14-bit controllers, NRPN, relative encoders, motor faders.
- Not tested with a real controller: the tests send the messages through the test double of a MIDI input.
