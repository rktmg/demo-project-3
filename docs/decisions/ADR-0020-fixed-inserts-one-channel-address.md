# ADR-0020: Mixer Inserts are fixed channels, and every channel has one address

Status: Accepted (owner's request of 2026-12-25: two modes with different workflows, one project, one mixer, one engine)

## Context
The owner asked for Studio Mode where a new track gets its mixer channel by itself, and Beat Lab where the mixer is there already
and the user routes clips to it by hand, with routing, effects and automation the same in both.

Two things stood against it:

1. Assigning a clip to an unused Insert made the clip's Studio track the strip of that Insert (`Track.insert_number`). The next
   assignment moved the strip again, so a "fixed" channel took over a Studio track and lost it, depending on the order of the clicks.
2. The effect, send and automation commands took a track id. On an Insert they were refused, so an Insert's effects could be added
   and removed but not opened or turned.

## Decision
1. **An Insert is a channel of its own.** `assign_clip_insert` sets the clip's Insert and nothing else. It never changes a track. Any
   number of clips, from any tracks, may share an Insert.
2. **Projects saved before this keep their sound.** A track that already carries an `insertNumber` stays the strip of that Insert.
   Nothing creates that state any more.
3. **`ChannelRef` is the address of a mixer channel** (`TrackStrip(id)` or `Insert(n)`). `AddEffect`, `AddHostedEffect`,
   `RemoveEffect`, `MoveEffect`, `SetEffect`, `SetSidechain`, `AddSend`, `RemoveSend`, the automation targets and the check for
   routing loops all take it. `yamaar_model::strip` is the one place that finds or makes the record behind it.
4. **An Insert's record is sparse**: it is made by the first edit that needs it and goes away when it holds nothing.
5. **Both modes show it.** Beat Lab's mixer is the row of Inserts. Studio's mixer shows the Inserts in use after the tracks; no strip
   that was there moves. The Plugins tab edits the chain of a selected Insert in both modes with the controls of a track's chain.
6. **An Insert's strip has a stable id in the engine** (`inserts::virtual_base`, at least 2^40). It was the highest track id plus one,
   so adding a track moved every Insert, which a plug-in, known by its strip and effect id, does not survive.
7. **Hosted plug-ins work on Inserts** (effects; an Insert has no notes for an instrument).

A clip on a frozen track, a clip that is not audio, and a route that would make a loop are refused with the reason.

## Consequences
- The file format does not change (version 22); the records exist since version 18.
- Rendering of existing projects is unchanged, except for the assignment made after this change.
- Tests that made a track-carried Insert through an assignment now set `insert_number` themselves, as an older project has it. The
  assertions about taking over a strip were replaced by assertions that it does not happen.
- Not done: automation lanes for effect parameters and send levels of an Insert on screen (the commands and the engine take them),
  and automation of a hosted plug-in's parameters on an Insert.
