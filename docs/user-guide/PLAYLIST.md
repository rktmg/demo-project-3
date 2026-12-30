# Playlist and arrangement

The "Playlist" is the clip timeline of Studio Mode: its rows are *tracks* (linear arrangement), with a ruler, playhead, zoom, scroll, snap and grid. Status: **IMPLEMENTED** (headless-tested, Linux).

## Clips

* Audio clips, MIDI clips and pattern clips. Gestures (`crates/yamaar-ui/src/app/arr.rs`): move (whole selection, snapped), resize from either edge, split with the **Knife** tool or **Edit > Split at Playhead** (key S), duplicate (Ctrl+D), delete (Del), select all (Ctrl+A), marquee, **Lasso** and **Range** tools, a **Time Stretch** tool (as listed in the Tool menu; its behaviour for clips is not documented here: UNVERIFIED), copy/cut/paste (`app/clip_clipboard.rs`).
* Clips can be moved **between tracks**.
* **Follow Playhead** (Options) scrolls the view with the playhead.
* Each edit is one undo step.
* An audio clip shows the waveform of what it plays, with its fades. "(file missing)" after the name means the audio file is not where the project says.
* **Crossfade**: let two audio clips overlap, right-click one: *Crossfade overlap*. One fades out while the other fades in, at an even loudness. With several clips selected it works on those that overlap each other.

## Automation

Every knob and fader can be automated: volume, pan, sends, effect knobs and plug-in parameters, on tracks, Mixer Inserts, Returns and the Master. Right-click the control (for a plug-in parameter: its name):

* **Show automation lane** opens its curve: a track's lane in Studio Mode, else the **strip under the tracks**, which has the time axis of the arrangement.
* **New automation clip** puts a clip on the arrangement that drives this control: over the loop range when there is one, else four bars from the playhead. It is moved, split, copied and deleted like any clip, on the *Automation* track. After the clip the control keeps its last value until the next clip of the same control. Where no clip plays, the lane or the knob counts. Muting its track switches it off (so does a legacy lane Mute of an older project, [BEAT-STATION.md](BEAT-STATION.md)).
* With an automation clip selected, **Give this control to the selected automation clip** changes what the clip drives.

In the strip: double-click for a new point, drag to move it, *Delete* or its right-click menu to remove it, and choose *Straight line*, *Smooth curve* or *Hold, then jump* for the way to the next point. The menu also has *Turn into an automation clip* and *Show other automation*. Double-click an automation clip (or *Edit curve* in its menu) to open it. **Automation Write** (header) records whatever you turn while the song plays.

## Tempo changes

Right-click the ruler: *Tempo change here...* and type the new tempo. A tag on the ruler shows it; from there on it holds until the next tag. Drag the tag to move it, double-click it to type another tempo, or use *Delete tempo change* in its menu. The tempo box in the header shows the tempo at the playhead and changes that piece of the song. Clips and notes keep their bars. Audio keeps its own speed unless *tempo sync* is on in its edit. The tempo jumps; it does not glide. PAT mode plays at the first tempo.

## Takes

Record over audio, or go round a loop with *Loop recording: every round of the loop is a take* (right-click Record), and nothing is lost: the takes appear in the strip under the tracks, one row each. Drag over a part of a row to use that part, or double-click a row to play that take everywhere; the change from one take to another gets a short crossfade. The menu of a row renames and deletes a take, and *Keep what is chosen, forget the other takes* ends the choosing. *Show takes* in the clip's menu opens the rows again. Takes are for audio only.

## Markers

Right-click the ruler: *Add marker here* (Intro, Verse, Chorus ... or a name of your own). Click a marker to go there, drag it to move it, double-click to rename it. Its right-click menu also has *Loop this section* (up to the next marker) and *Delete marker*. Markers are part of the project and saved with it.

## Pattern clips

Pattern clips refer to a pattern of the Channel Rack. A **linked copy** shares the pattern; **Make unique** gives the copy its own. Pattern tracks and placement: [BEAT-STATION.md](BEAT-STATION.md).

## Loop, punch, pre-roll

Loop range and loop switch belong to the transport; *Punch In / Out* and *Pre-roll* are in the Options menu. The punch range is the loop range; punch and pre-roll are **not saved** with the project. These were tested with test doubles, not with hardware.

## Where it lives

`crates/yamaar-ui/src/arrangement.rs`, `timeline.rs`, `strip.rs`, `tracklist.rs`, `app/strip.rs`, `app/controls.rs`, `app/tempo.rs`, `app/arr.rs`, `app/pat_song.rs`, `app/pattern_place.rs`, `app/pattern_links.rs`; model rules in `crates/yamaar-model/src/lanes.rs`, `patterns.rs`, `autoclip.rs`, `tempo.rs`, `takes.rs`. Why it is like this: ADR-0025, 0026, 0027 in [../decisions/](../decisions/README.md).
