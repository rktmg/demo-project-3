# ADR-0025: Automation clips, one strip for every curve, one menu on every control

Status: Accepted (owner's request of 2026-12-26); extends ADR-0020

## Context
Volume and pan had lanes. The effect knobs, sends and plug-in parameters of a channel could hold automation in the project, but there
was no place on screen to draw it for a Mixer Insert. Beat Lab had no automation clips, the usual way to automate in a pattern workflow.

## Decision
1. **An automation clip is a clip** (`type: "automation"`, `yamaar_model::autoclip`). It holds a target and a curve, and is moved, cut,
   copied, resized, muted and deleted like any other clip, in both modes. In Beat Lab it stands on any lane. In Studio Mode it stands
   on a track called "Automation", which is made with the first one.
2. **What plays**: inside its range the clip drives the control. After it the control keeps the clip's last value until the next clip
   of the same control. Where no clip has played yet, the control's lane applies, or its knob. Mute of the clip's track or lane
   switches it off. Solo does not touch it.
3. **The engine knows no automation clips.** `autoclip::resolve` writes what they play into the lanes of the copy the renderer is built
   from, so live playback, export, freeze and stems are the same code and the same result.
4. **One strip under the tracks** (`yamaar-ui/src/strip.rs`) shows one curve on the time axis of the arrangement: the lane of a control
   or the curve of a clip. Every control has one: volume, pan, sends, effect knobs and plug-in parameters, of a track, an Insert, a
   Return and the Master.
5. **One right-click menu on every control**: *Show automation lane*, *New automation clip*, *Clear automation lane*, *MIDI learn*
   (ADR-0028). The faders and pans of an Insert have it at the end of the menu they had.
6. **Automation Write records every control**, also the effect knobs of an Insert.
7. A control is addressed by `fx::AutoTarget` everywhere: lanes, clips, commands, MIDI learn.

## Storage
Clip keys `automationTarget` (`{track | insert, control, send, effect, param}`), `automationPoints` (`[{beat, value, curve}]`, in beats
of the clip's content) and `patternOffset`. The format version stays 22. A version from before keeps such a clip and does not play it.

## Consequences
- A clip whose control was deleted stays on the arrangement and does nothing. To give it another control, select it and use *Give this
  control to the selected automation clip* in the menu of that control.
- Not done: LFO shapes, one clip for several controls, automation of the tempo or of Beat Station channel knobs.
